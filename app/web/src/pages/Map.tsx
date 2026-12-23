import "maplibre-gl/dist/maplibre-gl.css";
import { LngLatBounds, Map as MapView, Marker, NavigationControl, setWorkerUrl, type GeoJSONSource } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url";
import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { call, CHAINS, day, NAMES, signed, useApi, type Chain, type Lot, type Place, type Store, type StorePin } from "../api";
import { Lines, Status } from "../charts";

setWorkerUrl(workerUrl);

type Choice = { kind: "store"; id: string } | { kind: "lot"; id: number } | null;
type Shape = { outline: [number, number][]; roof?: [number, number][] | null };

const US = new LngLatBounds([-124.6, 24.8], [-67, 49.2]);
/** From here in, the map shows aerial photos and a click can ask for a lot. */
const CLOSE = 14;
const dark = () => matchMedia("(prefers-color-scheme: dark)").matches;
const collection = (features: GeoJSON.Feature[]): GeoJSON.FeatureCollection => ({ type: "FeatureCollection", features });

export default function MapPage() {
  const box = useRef<HTMLDivElement>(null);
  const map = useRef<MapView | null>(null);
  const pin = useRef<Marker | null>(null);
  const [ready, setReady] = useState(false);
  const [near, setNear] = useState(false);
  const [choice, setChoice] = useState<Choice>(null);
  const [spot, setSpot] = useState<{ lat: number; lon: number } | null>(null);
  const [only, setOnly] = useState<Chain | null>(null);
  const [problem, setProblem] = useState<string>();
  const [asking, setAsking] = useState(false);
  const pins = useApi<StorePin[]>("/stores");
  const lots = useApi<Lot[]>("/lots", (all) => all.some((l) => l.status === "queued" || l.status === "reading"));
  const store = useApi<Store>(choice?.kind === "store" ? `/stores/${choice.id}` : null);
  const lot = choice?.kind === "lot" ? lots.data?.find((l) => l.id === choice.id) : undefined;

  useEffect(() => {
    const view = new MapView({
      container: box.current!, style: `https://tiles.openfreemap.org/styles/${dark() ? "dark" : "positron"}`,
      bounds: US, fitBoundsOptions: { padding: 24 }, maxZoom: 18.5, attributionControl: { compact: true },
    });
    map.current = view;
    view.addControl(new NavigationControl({ showCompass: false }), "top-right");
    view.once("style.load", () => {
      view.addSource("photo", { type: "raster", tileSize: 256, maxzoom: 16, attribution: "Imagery: USGS", tiles: ["https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/{z}/{y}/{x}"] });
      view.addLayer({ id: "photo", type: "raster", source: "photo", minzoom: CLOSE, paint: { "raster-opacity": ["interpolate", ["linear"], ["zoom"], CLOSE, 0, CLOSE + 0.8, 1] } });
      for (const id of ["shape", "stores", "lots"]) view.addSource(id, { type: "geojson", data: collection([]) });
      view.addLayer({ id: "shape", type: "fill", source: "shape", paint: { "fill-color": ["match", ["get", "part"], "lot", "#35a7e0", "#ffffff"], "fill-opacity": ["match", ["get", "part"], "lot", 0.34, 0.2] } });
      view.addLayer({ id: "edge", type: "line", source: "shape", paint: { "line-color": ["match", ["get", "part"], "lot", "#35a7e0", "#ffffff"], "line-width": 3 } });
      const size = (big: number) => ["interpolate", ["linear"], ["zoom"], 3, 3.5 * big, 9, 6.5 * big, 15, 8 * big, 16, 5 * big] as never;
      const fade = ["interpolate", ["linear"], ["zoom"], 15.4, 1, 16.2, 0] as never; // up close, the outline says it all
      view.addLayer({ id: "stores", type: "circle", source: "stores", paint: { "circle-radius": size(1), "circle-opacity": fade, "circle-stroke-opacity": fade, "circle-color": dark() ? "#6bb3d6" : "#2e6f8e", "circle-stroke-width": 1.5, "circle-stroke-color": dark() ? "#10191e" : "#ffffff" } });
      view.addLayer({ id: "lots", type: "circle", source: "lots", paint: { "circle-radius": size(1.3), "circle-opacity": fade, "circle-stroke-opacity": fade, "circle-color": "#e3120b", "circle-stroke-width": 2, "circle-stroke-color": "#ffffff" } });
      for (const layer of ["stores", "lots"]) {
        view.on("mouseenter", layer, () => (view.getCanvas().style.cursor = "pointer"));
        view.on("mouseleave", layer, () => (view.getCanvas().style.cursor = ""));
      }
      setReady(true);
    });
    view.on("zoom", () => setNear(view.getZoom() >= CLOSE));
    view.on("click", (e) => {
      const hit = view.queryRenderedFeatures([[e.point.x - 5, e.point.y - 5], [e.point.x + 5, e.point.y + 5]], { layers: ["stores", "lots"].filter((l) => view.getLayer(l)) })[0];
      setProblem(undefined);
      if (hit) {
        setSpot(null);
        setChoice(hit.layer.id === "stores" ? { kind: "store", id: hit.properties.id } : { kind: "lot", id: hit.properties.id });
      } else if (view.getZoom() >= CLOSE) {
        setSpot({ lat: e.lngLat.lat, lon: e.lngLat.lng });
      }
    });
    return () => view.remove();
  }, []);

  const shown = useMemo(() => pins.data?.filter((s) => !only || s.chain === only) ?? [], [pins.data, only]);
  const point = (p: { id: string | number; lat: number; lon: number }): GeoJSON.Feature => ({ type: "Feature", properties: { id: p.id }, geometry: { type: "Point", coordinates: [p.lon, p.lat] } });
  useEffect(() => {
    if (ready) (map.current!.getSource("stores") as GeoJSONSource).setData(collection(shown.map(point)));
  }, [ready, shown]);
  useEffect(() => {
    if (ready) (map.current!.getSource("lots") as GeoJSONSource).setData(collection((lots.data ?? []).map(point)));
  }, [ready, lots.data]);

  // Draw the chosen outline and fly to it once.
  const shape: Shape | undefined = choice?.kind === "store" ? store.data : lot;
  const shapeKey = shape && choice ? `${choice.kind}${choice.id}` : "";
  useEffect(() => {
    if (!ready) return;
    const view = map.current!;
    const part = (ring: [number, number][], name: string): GeoJSON.Feature => ({ type: "Feature", properties: { part: name }, geometry: { type: "Polygon", coordinates: [ring] } });
    (view.getSource("shape") as GeoJSONSource).setData(collection(shape ? [part(shape.outline, "lot"), ...(shape.roof ? [part(shape.roof, "roof")] : [])] : []));
    if (shape) {
      const all = [...shape.outline, ...(shape.roof ?? [])];
      view.fitBounds(all.reduce((b, p) => b.extend(p), new LngLatBounds(all[0]!, all[0]!)), { padding: 70, maxZoom: 17.4, duration: matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 1600 });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready, shapeKey]);

  useEffect(() => {
    pin.current?.remove();
    pin.current = spot && map.current ? new Marker({ color: "#e3120b" }).setLngLat([spot.lon, spot.lat]).addTo(map.current) : null;
  }, [spot]);

  const measure = async () => {
    if (!spot) return;
    setAsking(true);
    setProblem(undefined);
    try {
      const added = await call<Lot>("/lots", "POST", spot);
      setSpot(null);
      lots.set([added, ...(lots.data ?? []).filter((l) => l.id !== added.id)]);
      lots.reload();
      setChoice({ kind: "lot", id: added.id });
    } catch (e) {
      setProblem((e as Error).message);
    }
    setAsking(false);
  };
  const go = (p: Place) => {
    setChoice(null);
    setSpot(null);
    map.current?.flyTo({ center: [p.lon, p.lat], zoom: 16.6 });
  };

  return (
    <div className="map-page">
      <aside className="side">
        {choice ? (
          <>
            <button className="plain" style={{ justifySelf: "start", marginLeft: -8 }} onClick={() => setChoice(null)}>← All lots</button>
            {choice.kind === "store" ? (store.data ? <StorePanel store={store.data} /> : <Status error={store.error} />)
              : lot ? <LotPanel lot={lot} changed={lots.reload} removed={() => { setChoice(null); lots.reload(); }} /> : <Status error={lots.error} />}
          </>
        ) : (
          <>
            <div className="stack">
              <h1 style={{ fontSize: 34 }}>How busy is that parking lot?</h1>
              <p>Parked cars bounce radar back to space. Pick any lot in the US and see how its latest evenings compare with its own normal.</p>
            </div>
            <Search go={go} />
            {(lots.data?.length ?? 0) > 0 && (
              <section>
                <h3>Lots you are watching</h3>
                <ul className="list">
                  {lots.data!.map((l) => (
                    <li key={l.id}>
                      <button onClick={() => setChoice({ kind: "lot", id: l.id })}><span className="clip">{l.name}</span><LotTag lot={l} /></button>
                    </li>
                  ))}
                </ul>
              </section>
            )}
            <section className="stack">
              <h3>Stores measured since 2018</h3>
              <p className="small muted">{pins.data ? `${shown.length} blue dots. Click one to see its history.` : pins.error ?? "Loading…"}</p>
              <div className="chips" role="group" aria-label="Show one chain">
                <button aria-pressed={!only} onClick={() => setOnly(null)}>All</button>
                {CHAINS.map((c) => <button key={c} aria-pressed={only === c} onClick={() => setOnly(only === c ? null : c)}>{NAMES[c]}</button>)}
              </div>
            </section>
          </>
        )}
      </aside>
      <div className="map">
        <div ref={box} aria-label="Map" />
        {spot ? (
          <div className="ask" role="dialog" aria-label="Measure this lot">
            <span>{asking ? "Finding the lot…" : problem ?? "Measure this parking lot?"}</span>
            {!problem && <button className="main" disabled={asking} onClick={measure}>Measure</button>}
            <button className="plain" onClick={() => { setSpot(null); setProblem(undefined); }}>{problem ? "Close" : "Cancel"}</button>
          </div>
        ) : near && !choice && <div className="hint">Click a parking lot to measure it</div>}
      </div>
    </div>
  );
}

function Search({ go }: { go: (p: Place) => void }) {
  const [text, setText] = useState("");
  const [found, setFound] = useState<Place[]>();
  const [note, setNote] = useState<string>();
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (text.trim().length < 3) return setNote("Type at least three letters.");
    setNote("Searching…");
    try {
      const places = await call<Place[]>(`/places?q=${encodeURIComponent(text.trim())}`);
      setFound(places);
      setNote(places.length ? undefined : "Nothing found. Try adding the city.");
    } catch (err) {
      setNote((err as Error).message);
    }
  };
  return (
    <form className="stack" onSubmit={submit}>
      <div className="search">
        <input aria-label="Shop or address" placeholder="Costco, Austin Texas" value={text} onChange={(e) => setText(e.target.value)} />
        <button className="main">Find</button>
      </div>
      {note && <p className="small muted" role="status">{note}</p>}
      {found && found.length > 0 && (
        <ul className="list">
          {found.map((p) => (
            <li key={`${p.lat},${p.lon}`}>
              <button type="button" onClick={() => go(p)}><span className="clip" style={{ gridColumn: "1 / -1" }}>{p.name}</span></button>
            </li>
          ))}
        </ul>
      )}
    </form>
  );
}

const WORDS = { busier: "Busier than usual", usual: "About usual", quieter: "Quieter than usual" };

function LotTag({ lot }: { lot: Lot }) {
  if (lot.status === "failed") return <span className="tag quieter">Failed</span>;
  if (lot.status !== "ready") return <span className="tag">{lot.total ? `${Math.round((lot.progress / lot.total) * 100)}%` : "Waiting"}</span>;
  const last = lot.evenings.at(-1);
  return last ? <span className={`tag ${last.label}`}>{WORDS[last.label].replace(" than usual", "")}</span> : <span className="tag">No data</span>;
}

function LotPanel({ lot, changed, removed }: { lot: Lot; changed: () => void; removed: () => void }) {
  const [note, setNote] = useState<string>();
  const act = (path: string, method: string, then: () => void) => call(path, method).then(then, (e: Error) => setNote(e.message));
  const last = lot.evenings.at(-1);
  const busy = lot.status === "queued" || lot.status === "reading";
  const recent = lot.evenings.slice(-10).reverse();
  return (
    <>
      <div className="stack">
        <h2>{lot.name}</h2>
        <p className="small muted">{lot.lot_m2.toLocaleString()} m², about {Math.round(lot.lot_m2 / 100)} radar pixels{lot.lot_m2 < 5000 && ". This is a small lot, so expect noisy readings"}.</p>
      </div>
      {busy && (
        <div className="stack">
          <p>{lot.total ? `Reading satellite pass ${lot.progress} of ${lot.total}` : "Listing a year of satellite passes…"}</p>
          <div className="progress" role="progressbar" aria-valuenow={lot.progress} aria-valuemax={lot.total}><i style={{ width: `${lot.total ? (lot.progress / lot.total) * 100 : 3}%` }} /></div>
          <p className="small muted">This takes about a minute. You can leave this page.</p>
        </div>
      )}
      {lot.status === "failed" && <p className="note warn">{lot.error}</p>}
      {!busy && last && (
        <>
          <div className="stack">
            <p className={`big ${last.label === "busier" ? "good" : last.label === "quieter" ? "bad" : ""}`}>{WORDS[last.label]}</p>
            <p>On {day(last.taken)} at about 6 pm, the latest pass, it read {signed(last.db)} dB against its normal.</p>
          </div>
          <Lines
            label="Every evening pass of the last year" height={180} top={3} bottom={-4}
            lines={[{ name: "Lot", color: "var(--full)", values: lot.evenings.map((e) => e.db) }, { name: "Building beside it", color: "var(--roof)", values: lot.evenings.map((e) => e.roof_db) }]}
            labels={lot.evenings.map((e) => day(e.taken) + (e.holiday ? ` (${e.holiday})` : ""))}
            ticks={(i) => (i % Math.ceil(lot.evenings.length / 4) === 0 ? day(lot.evenings[i]!.taken, false) : null)}
            dots={lot.evenings.flatMap((e, i) => (e.holiday ? [{ at: i, value: e.db, title: `${e.holiday}, ${day(e.taken)}: ${signed(e.db)} dB` }] : []))}
          />
          <table>
            <thead><tr><th>Evening</th><th>Reading</th><th /></tr></thead>
            <tbody>{recent.map((e) => <tr key={e.taken}><td>{day(e.taken)}{e.holiday && <span className="muted"> {e.holiday}</span>}</td><td>{signed(e.db)}</td><td><span className={`tag ${e.label}`}>{e.label}</span></td></tr>)}</tbody>
          </table>
          <div className="card small stack">
            <h3>How far to trust one evening</h3>
            <p>Not far. On stores we could check, "quieter" caught 62% of evenings when the store was closed, and was wrong on about 5% of ordinary ones. Rain and snow also change the reading. Look for several in a row.</p>
          </div>
        </>
      )}
      {!busy && !last && lot.status === "ready" && <p className="note">There are too few passes over this lot to say what is normal.</p>}
      {note && <p className="note warn" role="alert">{note}</p>}
      <div className="row">
        <button disabled={busy} onClick={() => act(`/lots/${lot.id}/refresh`, "POST", changed)}>Check for new passes</button>
        <button className="plain" onClick={() => act(`/lots/${lot.id}`, "DELETE", removed)}>Stop watching</button>
      </div>
    </>
  );
}

function StorePanel({ store }: { store: Store }) {
  const months = store.monthly.lot.map((_, i) => new Date(2018, i, 1).toLocaleDateString("en-US", { month: "short", year: "numeric" }));
  const spot = (iso: string) => (Number(iso.slice(0, 4)) - 2018) * 12 + Number(iso.slice(5, 7)) - 1;
  return (
    <>
      <div className="stack">
        <h2>{NAMES[store.chain]}, {store.area}</h2>
        <p className="small muted">{store.lot_m2.toLocaleString()} m² lot, about {Math.round(store.lot_m2 / 100)} radar pixels.</p>
      </div>
      {store.excluded && <p className="note warn">Left out of the chain results. Its roof changed too much, so it was probably built or rebuilt since 2018.</p>}
      <Lines
        label="Lot and roof brightness by month" height={210} top={3} bottom={-5}
        lines={[{ name: "Lot", color: "var(--full)", values: store.monthly.lot }, { name: "Roof", color: "var(--roof)", values: store.monthly.roof }]}
        labels={months} ticks={(i) => (i % 24 === 0 ? String(2018 + i / 12) : null)}
        dots={store.holidays.map((h) => ({ at: spot(h.day), value: h.db, title: `${day(h.day)}: ${signed(h.db)} dB` }))}
      />
      <p className="small">When both lines move together, it is weather or the satellite. Cars only change the lot.</p>
      {store.holidays.length > 0 && (
        <section>
          <h3>Holiday evenings</h3>
          <table><tbody>{store.holidays.map((h) => <tr key={h.day}><td>{day(h.day)}</td><td>{signed(h.db)} dB</td></tr>)}</tbody></table>
        </section>
      )}
    </>
  );
}
