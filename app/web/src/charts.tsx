import { useLayoutEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";
import { signed } from "./api";

export function useWidth() {
  const ref = useRef<SVGSVGElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const seen = new ResizeObserver(([e]) => e && setWidth(e.contentRect.width));
    if (ref.current) seen.observe(ref.current);
    return () => seen.disconnect();
  }, []);
  return [ref, width] as const;
}

export function Status({ error, children }: { error?: string; children?: ReactNode }) {
  return error ? <p className="note warn" role="alert">{error}</p> : <div className="loading">{children ?? "Loading…"}</div>;
}

export function Bar({ name, value, range = 0, max, children }: { name: string; value: number; range?: number; max: number; children: ReactNode }) {
  const at = (v: number) => 50 + Math.max(-1, Math.min(1, v / max)) * 50;
  const [from, to] = [at(Math.min(0, value)), at(Math.max(0, value))];
  return (
    <div className="bar">
      <b>{name}</b>
      <div className="track">
        <i style={{ left: `${from}%`, width: `${to - from}%`, background: value < 0 ? "var(--empty)" : "var(--full)" }} />
        {range > 0 && <u style={{ left: `${at(value - range)}%`, width: `${at(value + range) - at(value - range)}%` }} />}
      </div>
      <span className="small">{children}</span>
    </div>
  );
}

export type Line = { name: string; color: string; values: (number | null)[]; range?: (number | null)[] };

/** Lines over time with a shared read-out. `labels` names every step; `ticks` picks the ones to print. */
export function Lines({ lines, labels, ticks, top, bottom, height = 190, dots = [], label, digits = 2 }: {
  lines: Line[]; labels: string[]; ticks: (i: number) => string | null; top: number; bottom: number; height?: number; digits?: number;
  dots?: { at: number; value: number; title: string }[]; label: string;
}) {
  const [ref, width] = useWidth();
  const [over, setOver] = useState<number | null>(null);
  const n = labels.length;
  const x = (i: number) => 44 + (i * (width - 54)) / Math.max(1, n - 1);
  const y = (v: number) => 8 + ((top - Math.max(bottom, Math.min(top, v))) / (top - bottom)) * (height - 34);
  const path = (v: (number | null)[]) => v.map((d, i) => (d == null ? "" : `${i && v[i - 1] != null ? "L" : "M"}${x(i).toFixed(1)} ${y(d).toFixed(1)}`)).join("");
  const band = (l: Line) => {
    const ok = l.values.flatMap((v, i) => (v != null && l.range?.[i] != null ? [[i, v, l.range[i]!] as const] : []));
    return [...ok.map(([i, v, r]) => `${x(i)},${y(v + r)}`), ...ok.reverse().map(([i, v, r]) => `${x(i)},${y(v - r)}`)].join(" ");
  };
  const move = (e: PointerEvent<SVGSVGElement>) => {
    const left = e.currentTarget.getBoundingClientRect().left;
    setOver(Math.max(0, Math.min(n - 1, Math.round(((e.clientX - left - 44) / (width - 54)) * (n - 1)))));
  };
  return (
    <div>
      <svg ref={ref} className="chart" style={{ height }} role="img" aria-label={label} onPointerMove={move} onPointerDown={move} onPointerLeave={() => setOver(null)}>
        {width > 0 && (
          <>
            {[top, 0, bottom].map((v) => (
              <g key={v}>
                <line x1={44} x2={width - 10} y1={y(v)} y2={y(v)} stroke="var(--rule)" />
                <text x={0} y={y(v) + 4}>{v ? signed(v, Number.isInteger(v) ? 0 : 1) : "usual"}</text>
              </g>
            ))}
            {lines.map((l) => l.range && <polygon key={l.name} points={band(l)} fill={l.color} opacity={0.18} />)}
            {lines.map((l) => <path key={l.name} d={path(l.values)} fill="none" stroke={l.color} strokeWidth={2} strokeLinejoin="round" />)}
            {dots.map((d) => (
              <circle key={d.title} cx={x(d.at)} cy={y(d.value)} r={5} fill="var(--empty)" stroke="var(--bg)" strokeWidth={2}><title>{d.title}</title></circle>
            ))}
            {labels.map((_, i) => {
              const t = ticks(i);
              return t && <text key={i} x={x(i)} y={height - 4} textAnchor={i === 0 ? "start" : "middle"}>{t}</text>;
            })}
            {over != null && <line x1={x(over)} x2={x(over)} y1={8} y2={height - 26} stroke="var(--ink)" />}
          </>
        )}
      </svg>
      <p className="small muted" style={{ marginTop: 8 }} aria-live="polite">
        {over == null ? <span className="key">{lines.map((l) => <span key={l.name} style={{ "--c": l.color } as React.CSSProperties}>{l.name}</span>)}</span>
          : <><b>{labels[over]}</b>: {lines.map((l) => `${l.name.toLowerCase()} ${l.values[over] == null ? "no data" : `${signed(l.values[over]!, digits)} dB`}`).join(", ")}</>}
      </p>
    </div>
  );
}

export type Group = { label: string; bars: { value: number; range?: number; color: string; title: string }[] };

/** Upright bars around a zero line. */
export function Columns({ groups, top, bottom, height, values = false, label }: { groups: Group[]; top: number; bottom: number; height: number; values?: boolean; label: string }) {
  const [ref, width] = useWidth();
  const slot = (width - 50) / groups.length;
  const y = (v: number) => 16 + ((top - v) / (top - bottom)) * (height - 50);
  return (
    <svg ref={ref} className="chart" style={{ height }} role="img" aria-label={label}>
      {width > 0 && groups.map((g, i) => {
        const wide = Math.min(76, slot * 0.66);
        const each = wide / g.bars.length;
        const middle = 48 + (i + 0.5) * slot;
        return (
          <g key={g.label}>
            {g.bars.map((b, k) => {
              const left = middle - wide / 2 + k * each + (k ? 1 : 0);
              const center = left + each / 2;
              return (
                <g key={b.title}>
                  <rect x={left} width={Math.max(1, each - 1)} y={Math.min(y(0), y(b.value))} height={Math.abs(y(b.value) - y(0))} rx={3} fill={b.color}><title>{b.title}</title></rect>
                  {b.range != null && <line x1={center} x2={center} y1={y(Math.max(bottom, b.value - b.range))} y2={y(Math.min(top, b.value + b.range))} stroke="var(--ink)" strokeWidth={1.5} />}
                  {values && <text className="strong" x={center} y={y(b.value) + (b.value > 0 ? -6 : 17)} textAnchor="middle">{signed(b.value, 1)}</text>}
                </g>
              );
            })}
            {(slot > 44 || i % 2 === 0) && <text x={middle} y={height - 4} textAnchor="middle">{g.label}</text>}
          </g>
        );
      })}
      {width > 0 && <><line x1={48} x2={width} y1={y(0)} y2={y(0)} stroke="var(--ink)" /><text x={0} y={y(0) + 4}>usual</text></>}
    </svg>
  );
}
