import { useState } from "react";
import { CHAINS, NAMES, signed, useApi, type Evidence as Data } from "../api";
import { Bar, Columns, Status } from "../charts";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const NOTES = {
  Christmas: "All five chains close on Christmas Day.",
  Thanksgiving: "Walmart and Target opened on Thanksgiving evening until 2019, so pick a single year for those two.",
  Easter: "Walmart stays open on Easter. The others are closed or closing around 6 pm.",
};
type Holiday = keyof typeof NOTES;

export function Evidence() {
  const { data, error } = useApi<Data>("/evidence");
  const [holiday, setHoliday] = useState<Holiday>("Christmas");
  const [year, setYear] = useState("");
  if (!data) return <Status error={error} />;
  const walmart = data.holidays.filter((h) => h.holiday === "Thanksgiving" && h.chain === "Walmart" && h.kind === "lot");
  const few = walmart.filter((h) => h.looks < 5);
  const years = [...new Set(data.holidays.filter((h) => h.holiday === holiday).map((h) => h.year))].sort((a, b) => b - a);
  const average = (chain: string, kind: string) => {
    const rows = data.holidays.filter((h) => h.holiday === holiday && h.chain === chain && h.kind === kind && (!year || h.year === Number(year)));
    const looks = rows.reduce((n, h) => n + h.looks, 0);
    return looks ? { db: rows.reduce((s, h) => s + h.db * h.looks, 0) / looks, looks } : null;
  };
  return (
    <>
      <div className="lead">
        <h1>The radar can tell when Walmart is packed, and when it is shut</h1>
        <p>Walmart lots at about 6 pm on Thanksgiving, against ordinary evenings at the same stores. In 2018 and 2019 they were open for Black Friday deals. Since 2020 they have closed for the day.</p>
      </div>
      <div className="stack">
        <Columns label="Walmart on Thanksgiving by year" height={320} top={2.6} bottom={-4} values
          groups={walmart.map((h) => ({ label: String(h.year), bars: [{ value: h.db, color: h.db > 0 ? "var(--full)" : "var(--empty)", title: `${h.year}: ${signed(h.db)} dB from ${h.looks} readings` }] }))} />
        {few.length > 0 && <p className="small muted">In dB. {few.map((h) => h.year).join(", ")} rest on fewer than five readings each, because fewer satellites were flying.</p>}
      </div>
      <div className="pair">
        <section className="section stack">
          <h2>It noticed Costco staying open later</h2>
          <p className="small muted">Costco moved Saturday closing from 6 pm to 7 pm in mid-2025. The Saturday dip shrank and Sunday's did not. Each pair is one July-to-June year against Tuesday and Wednesday, with 95% ranges.</p>
          <div className="key"><span style={{ "--c": "var(--full)" } as React.CSSProperties}>Saturday</span><span style={{ "--c": "var(--roof)" } as React.CSSProperties}>Sunday</span></div>
          <Columns label="Costco weekends by year" height={260} top={0.1} bottom={-1.7}
            groups={data.costco.filter((c) => c.from >= 2018).map((c) => ({ label: `’${String(c.from).slice(2)}–${String(c.from + 1).slice(2)}`, bars: [
              { value: c.saturday, range: c.saturday_range, color: "var(--full)", title: `Saturday, from July ${c.from}: ${signed(c.saturday)} dB` },
              { value: c.sunday, range: c.sunday_range, color: "var(--roof)", title: `Sunday, from July ${c.from}: ${signed(c.sunday)} dB` },
            ] }))} />
        </section>
        <section className="section stack">
          <h2>Holidays, chain by chain</h2>
          <div className="row">
            <select aria-label="Holiday" value={holiday} onChange={(e) => { setHoliday(e.target.value as Holiday); setYear(""); }}>{Object.keys(NOTES).map((h) => <option key={h}>{h}</option>)}</select>
            <select aria-label="Year" value={year} onChange={(e) => setYear(e.target.value)}><option value="">All years</option>{years.map((y) => <option key={y}>{y}</option>)}</select>
          </div>
          <div>
            {CHAINS.map((c) => {
              const [lot, roof] = [average(c, "lot"), average(c, "roof")];
              return lot && <Bar key={c} name={NAMES[c]} value={lot.db} max={3.5}><b>{signed(lot.db)} dB</b><br />roofs {roof ? signed(roof.db) : "no data"}, {lot.looks} readings</Bar>;
            })}
          </div>
          <p className="small muted">{NOTES[holiday]}</p>
        </section>
      </div>
      <section className="section stack">
        <h2>An average week at 6 pm</h2>
        <p className="small muted">Blue is fuller than that store's own average and red is emptier, in dB. Fridays run high and Sundays low, while roofs barely move.</p>
        <div className="scroll">
          <table className="heat">
            <thead><tr><th />{DAYS.map((d) => <th key={d}>{d}</th>)}</tr></thead>
            <tbody>
              {data.week.map((w) => (
                <tr key={w.kind + w.chain}>
                  <th style={{ whiteSpace: "nowrap" }}>{NAMES[w.chain]} {w.kind === "lot" ? "lots" : "roofs"}</th>
                  {w.days.map((v, i) => <td key={DAYS[i]} style={{ background: `color-mix(in srgb, var(${v < 0 ? "--empty" : "--full"}) ${Math.min(58, Math.abs(v) * 78).toFixed(0)}%, var(--bg))` }}>{signed(v)}</td>)}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </>
  );
}
