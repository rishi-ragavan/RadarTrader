import { useState } from "react";
import { call, day, NAMES, signed, useApi, type Desk, type Order, type Rule } from "../api";
import { Status } from "../charts";

const RULES: Record<Rule, [string, string]> = {
  follow: ["Buy fuller, short emptier", "The rule published research supports: fuller lots came before better earnings weeks."],
  reverse: ["Buy emptier, short packed", "The original idea behind this project. It takes the opposite side of every trade, so the log compares the two."],
};
const money = (v: number) => v.toLocaleString("en-US", { style: "currency", currency: "USD" });
const change = (v: number) => `${v < -0.004 ? "−" : v > 0.004 ? "+" : ""}${money(Math.abs(v))}`;

export function Practice() {
  const [rule, setRule] = useState<Rule>("follow");
  const [override, setOverride] = useState(false);
  const [note, setNote] = useState<{ text: string; bad?: boolean }>();
  const [busy, setBusy] = useState(false);
  const desk = useApi<Desk>(`/desk?rule=${rule}`);
  const orders = useApi<Order[]>("/orders");
  const act = async (path: string, method: string, body: unknown, text: string) => {
    setBusy(true);
    try {
      orders.set(await call<Order[]>(path, method, body));
      setNote({ text });
    } catch (e) {
      setNote({ text: (e as Error).message, bad: true });
    }
    setBusy(false);
  };
  const total = orders.data?.reduce((s, o) => s + (o.result ?? 0), 0) ?? 0;
  const held = desk.data?.blocked && !override;
  return (
    <>
      <div className="lead">
        <h1>Practise the trade, with pretend money</h1>
        <p>Orders use real share prices, delayed by some minutes. Nothing is sent to a broker. A few trades a year can't show whether a rule works, so treat the result as a demonstration.</p>
      </div>
      <section className="section stack">
        <div className="row" role="group" aria-label="Rule">{(Object.keys(RULES) as Rule[]).map((r) => <button key={r} aria-pressed={rule === r} onClick={() => { setRule(r); setNote(undefined); }}>{RULES[r][0]}</button>)}</div>
        <p className="small muted">{RULES[rule][1]}</p>
        {desk.data?.blocked && (
          <div className="note warn stack">
            <p><b>The safety checks have not passed, so orders are held back.</b> You can still place them to try the app. They will be marked as overrides.</p>
            <label className="row"><input type="checkbox" checked={override} onChange={(e) => setOverride(e.target.checked)} style={{ width: 20, minHeight: 20, accentColor: "var(--empty)" }} />Let me place them anyway</label>
          </div>
        )}
        {!desk.data ? <Status error={desk.error} /> : (
          <div className="scroll">
            <table>
              <thead><tr><th>Company</th><th>Lots</th><th>Rule says</th><th>Why</th><th /></tr></thead>
              <tbody>
                {desk.data.proposals.map((p) => {
                  const placed = orders.data?.some((o) => o.chain === p.chain && o.quarter === p.quarter && o.rule === rule);
                  return (
                    <tr key={p.chain}>
                      <td><b>{NAMES[p.chain]}</b> <span className="muted">{p.ticker}</span></td>
                      <td>{signed(p.db)} dB</td>
                      <td className={p.side === "buy" ? "good" : p.side === "short" ? "bad" : "muted"}>{p.side === "none" ? "No trade" : p.side === "buy" ? "Buy" : "Short"}</td>
                      <td className="small muted">{p.reason}</td>
                      <td>{p.side !== "none" && <button disabled={busy || held || placed || !orders.data} onClick={() => act("/orders", "POST", { chain: p.chain, rule, override }, `Placed: ${p.side} ${p.ticker}, ${money(1000)}.`)}>{placed ? "Placed" : "Place $1,000"}</button>}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
        {note && <p className={note.bad ? "note warn" : "note"} role="status">{note.text}</p>}
      </section>
      <section className="section stack">
        <div className="row" style={{ justifyContent: "space-between" }}>
          <h2>Order log</h2>
          {orders.data && orders.data.length > 0 && <p>Together: <b className={total < 0 ? "bad" : "good"}>{change(total)}</b></p>}
        </div>
        {!orders.data ? <Status error={orders.error} /> : orders.data.length === 0 ? <p className="muted">No practice orders yet.</p> : (
          <div className="scroll">
            <table>
              <thead><tr><th>Order</th><th>Rule</th><th>Placed</th><th>Paid</th><th>Latest</th><th>Result</th><th /></tr></thead>
              <tbody>
                {orders.data.map((o) => (
                  <tr key={o.id}>
                    <td><b className={o.side === "buy" ? "good" : "bad"}>{o.side === "buy" ? "Buy" : "Short"}</b> {o.ticker}{o.overridden && <span className="muted small"> override</span>}</td>
                    <td className="small">{RULES[o.rule][0]}</td>
                    <td>{day(o.placed_at)}</td>
                    <td>{money(o.price)}</td>
                    <td>{o.latest == null ? "no price" : money(o.latest)}{o.closed_at && <span className="muted small"> closed</span>}</td>
                    <td>{o.result == null ? "" : change(o.result)}</td>
                    <td style={{ whiteSpace: "nowrap" }}>
                      {!o.closed_at && <button className="plain" disabled={busy} onClick={() => act(`/orders/${o.id}/close`, "POST", undefined, `Closed ${o.ticker}.`)}>Close</button>}
                      <button className="plain" disabled={busy} onClick={() => act(`/orders/${o.id}`, "DELETE", undefined, `Removed ${o.ticker}.`)}>Remove</button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </>
  );
}
