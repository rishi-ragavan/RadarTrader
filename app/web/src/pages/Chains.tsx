import { useMemo, useState } from "react";
import { CHAINS, NAMES, signed, useApi, type ChainQuarter, type Overview } from "../api";
import { Bar, Lines, Status } from "../charts";

const sure = (value: number, se: number) => Math.abs(value) >= 2 * se;

function verdict(r: ChainQuarter) {
  if (!sure(r.lot, r.lot_se)) return "can't tell";
  if (r.roof != null && r.roof_se != null && sure(r.roof, r.roof_se)) return "roofs moved too";
  return r.lot > 0 ? "fuller" : "emptier";
}

export function Chains() {
  const chains = useApi<ChainQuarter[]>("/chains");
  const overview = useApi<Overview>("/overview");
  const quarters = useMemo(() => [...new Map((chains.data ?? []).map((r) => [r.quarter, r.label])).entries()].sort((a, b) => b[0] - a[0]), [chains.data]);
  const [picked, pick] = useState<number>();
  if (!chains.data || !overview.data) return <Status error={chains.error ?? overview.error} />;
  const { checks, areas, areas_total, left_out, blocked } = overview.data;
  // The newest quarter is still filling up, so start from the one before.
  const quarter = picked ?? quarters[1]?.[0] ?? quarters[0]?.[0];
  const rows = chains.data.filter((r) => r.quarter === quarter).sort((a, b) => b.lot - a.lot);
  const steps = [...quarters].reverse();
  const d = checks.drift;
  return (
    <>
      <div className="lead">
        <h1>{blocked ? "Not steady enough to trade on yet" : "The readings are steady enough to compare chains"}</h1>
        <p>
          {d && !d.pass ? `Store roofs should look the same every year. They shift by ${d.roof_sd.toFixed(3)} dB and the limit is 0.030, so a small change in a parking lot can't be told apart from a change in the satellite. ` : ""}
          {areas < areas_total ? `This is an early reading from ${areas} of ${areas_total} areas.` : `This uses all ${areas_total} areas.`}
        </p>
      </div>
      <div className="split">
        <section className="section stack">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <h2>Whose lots look fuller than a year ago?</h2>
            <select aria-label="Quarter" value={quarter} onChange={(e) => pick(Number(e.target.value))}>
              {quarters.map(([q, label], i) => <option key={q} value={q}>{label}{i === 0 ? " (in progress)" : ""}</option>)}
            </select>
          </div>
          <div>
            {rows.map((r) => (
              <Bar key={r.chain} name={NAMES[r.chain]} value={r.lot} range={1.96 * r.lot_se} max={0.5}><b>{signed(r.lot)} dB</b><br />{verdict(r)}</Bar>
            ))}
          </div>
          <p className="small muted">Each chain against the same quarter last year, relative to the other four. The thin line is the 95% range: if it crosses the middle, the change could be noise.</p>
        </section>
        <section className="card checks">
          <h2>Safety checks</h2>
          <div><b>Sees closed stores</b><span className="good">Passed in rehearsal</span><p className="small muted">Christmas 2025 scored 0.949 on lots and 0.549 on roofs, where 1 is perfect and 0.5 is guessing.</p></div>
          {checks.saturday && (
            <div><b>Sees half-full lots</b><Mark ok={checks.saturday.pass} no="Not shown" />
              <p className="small muted">Saturday reads {signed(checks.saturday.db, 3)} dB against midweek, give or take {(1.96 * checks.saturday.se).toFixed(3)}. It has to be clearly above zero.</p></div>
          )}
          {d && (
            <div><b>Readings hold steady</b><Mark ok={d.pass} no="Failing" />
              <p className="small muted">Roof drift is {d.roof_sd.toFixed(3)} dB. Two random halves of the areas agree {d.split_lot.toFixed(2)} on lots and {d.split_roof.toFixed(2)} on roofs.</p></div>
          )}
          <div><b>Stores left out</b><span>{left_out}</span><p className="small muted">Probably built or rebuilt since 2018.</p></div>
        </section>
      </div>
      <div className="pair">
        {CHAINS.map((c) => {
          const at = new Map(chains.data!.filter((r) => r.chain === c).map((r) => [r.quarter, r]));
          return (
            <section key={c} className="section stack">
              <h3>{NAMES[c]}</h3>
              <Lines
                label={`${NAMES[c]} by quarter`} height={165} top={0.5} bottom={-0.5}
                lines={[{ name: "Lots", color: "var(--full)", values: steps.map(([q]) => at.get(q)?.lot ?? null), range: steps.map(([q]) => (at.has(q) ? 1.96 * at.get(q)!.lot_se : null)) }, { name: "Roofs", color: "var(--roof)", values: steps.map(([q]) => at.get(q)?.roof ?? null) }]}
                labels={steps.map((s) => s[1])} ticks={(i) => (steps[i]![0] % 8 === 0 ? String(steps[i]![0] / 4) : null)}
              />
            </section>
          );
        })}
        <section className="card stack">
          <h3>Reading these charts</h3>
          <p className="small">A trustworthy signal has the blue line moving while grey stays flat. Move across a chart for values.</p>
        </section>
      </div>
    </>
  );
}

const Mark = ({ ok, no }: { ok: boolean; no: string }) => <span className={ok ? "good" : "bad"}>{ok ? "Pass" : no}</span>;
