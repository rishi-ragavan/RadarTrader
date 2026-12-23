import { monthName, NAMES, signed, day, useApi, type Market as Data } from "../api";
import { Status, useWidth } from "../charts";

type Month = Data["months"][number];
const KIND = {
  live: "Still moving. The radar number is stored near the end of the month, before the official one exists.",
  frozen: "Stored before the official number existed, and never changed since.",
  after: "Worked out afterwards, so this is a comparison and not a prediction.",
};

export function Market() {
  const { data, error } = useApi<Data>("/market");
  if (!data) return <Status error={error}>Fetching the latest contract prices…</Status>;
  const settled = data.months.filter((m) => m.rows.some((r) => r.official != null));
  const misses = settled.flatMap((m) => m.rows.flatMap((r) => (r.radar && r.official != null ? [Math.abs(r.radar.mid - r.official)] : [])));
  return (
    <>
      <div className="lead">
        <h1>Can a satellite beat the market at counting shoppers?</h1>
        <p>Kalshi lists contracts that pay on the real monthly foot traffic of the same five chains. Their prices are the best public guess, so they are the bar to beat. So far the radar is far less precise.</p>
      </div>
      {!data.online && <p className="note warn">Contract prices could not be loaded, so only stored numbers are shown.</p>}
      {misses.length > 0 && (
        <p className="note">Across {misses.length} official results, the radar's typical miss is <b>{(misses.reduce((a, b) => a + b, 0) / misses.length).toFixed(1)} points</b>. A week before payout, these contracts were typically within about 1 point.</p>
      )}
      {data.months.length === 0 && <p>There is nothing to compare yet.</p>}
      {data.months.map((m) => (
        <section key={m.month} className="section stack">
          <h2>{monthName(m.month)}</h2>
          <p className="small muted">{KIND[m.kind]}{m.made_at && ` Stored ${day(m.made_at)}.`}</p>
          <Compare month={m} />
        </section>
      ))}
      <section className="card stack">
        <h3>How to read this</h3>
        <p className="small">Every number is a chain's change in visits over a year, compared with the average of the chains shown, in percentage points. The radar's bar is its 95% range, cut off at 20 points. It is wide because one month holds few satellite passes, and because the link between radar and traffic is itself uncertain.</p>
      </section>
    </>
  );
}

function Compare({ month }: { month: Month }) {
  const [ref, width] = useWidth();
  const rows = month.rows.filter((r) => r.radar || r.market != null || r.official != null);
  const reach = 20;
  const x = (v: number) => 104 + ((Math.max(-reach, Math.min(reach, v)) + reach) / (2 * reach)) * (width - 116);
  const height = rows.length * 44 + 30;
  const has = (key: "market" | "official") => rows.some((r) => r[key] != null);
  return (
    <>
      <div className="key">
        <span style={{ "--c": "var(--full)" } as React.CSSProperties}>Radar</span>
        {has("market") && <span style={{ "--c": "var(--ink)" } as React.CSSProperties}>Market</span>}
        {has("official") && <span style={{ "--c": "var(--empty)" } as React.CSSProperties}>Official result</span>}
      </div>
      <svg ref={ref} className="chart" style={{ height }} role="img" aria-label={`Radar, market and official numbers for ${monthName(month.month)}`}>
        {width > 0 && (
          <>
            {[-20, -10, 0, 10, 20].map((v) => <g key={v}><line x1={x(v)} x2={x(v)} y1={0} y2={height - 24} stroke={v ? "var(--rule)" : "var(--muted)"} /><text x={x(v)} y={height - 6} textAnchor="middle">{v ? signed(v, 0) : "average"}</text></g>)}
            {rows.map((r, i) => {
              const y = i * 44 + 20;
              return (
                <g key={r.chain}>
                  <text className="strong" x={0} y={y + 5} style={{ fontSize: 15 }}>{NAMES[r.chain]}</text>
                  {r.radar && (
                    <g><title>{`Radar ${signed(r.radar.mid, 1)}, range ${signed(r.radar.low, 1)} to ${signed(r.radar.high, 1)}`}</title>
                      <rect x={x(r.radar.low)} width={x(r.radar.high) - x(r.radar.low)} y={y - 8} height={16} rx={8} fill="var(--full)" opacity={0.22} />
                      <circle cx={x(r.radar.mid)} cy={y} r={7} fill="var(--full)" stroke="var(--bg)" strokeWidth={2} /></g>
                  )}
                  {r.market != null && <rect x={x(r.market) - 5.5} y={y - 5.5} width={11} height={11} transform={`rotate(45 ${x(r.market)} ${y})`} fill="var(--ink)" stroke="var(--bg)" strokeWidth={2}><title>{`Market ${signed(r.market, 1)}`}</title></rect>}
                  {r.official != null && <rect x={x(r.official) - 2.5} y={y - 14} width={5} height={28} rx={2.5} fill="var(--empty)" stroke="var(--bg)" strokeWidth={1}><title>{`Official ${signed(r.official, 1)} (index ${r.official_index})`}</title></rect>}
                </g>
              );
            })}
          </>
        )}
      </svg>
    </>
  );
}
