import { useCallback, useEffect, useRef, useState } from "react";
import type { components } from "./schema";

type S = components["schemas"];
export type Overview = S["Overview"];
export type ChainQuarter = S["ChainQuarter"];
export type StorePin = S["StorePin"];
export type Store = S["Store"];
export type Evidence = S["Evidence"];
export type Lot = S["Lot"];
export type Place = S["Place"];
export type Market = S["Market"];
export type Desk = S["Desk"];
export type Order = S["Order"];
export type Chain = StorePin["chain"];
export type Rule = Desk["rule"];

export const CHAINS: Chain[] = ["Walmart", "Target", "HomeDepot", "Lowes", "Costco"];
export const NAMES: Record<Chain, string> = { Walmart: "Walmart", Target: "Target", HomeDepot: "Home Depot", Lowes: "Lowe's", Costco: "Costco" };

export async function call<T>(path: string, method = "GET", body?: unknown): Promise<T> {
  let answer: Response;
  try {
    answer = await fetch(`/api${path}`, { method, headers: body ? { "Content-Type": "application/json" } : undefined, body: body ? JSON.stringify(body) : undefined });
  } catch {
    throw new Error("The server is not answering. Is it running?");
  }
  if (answer.status === 204) return undefined as T;
  const data = await answer.json().catch(() => ({}));
  if (!answer.ok) throw new Error(typeof data.detail === "string" ? data.detail : "That request was not accepted.");
  return data as T;
}

/** Loads a path, and keeps asking while `again` says so. */
export function useApi<T>(path: string | null, again?: (data: T) => boolean) {
  const [state, set] = useState<{ path: string | null; data?: T; error?: string }>({ path: null });
  const [turn, setTurn] = useState(0);
  const keep = useRef(again);
  keep.current = again;
  useEffect(() => {
    if (!path) return;
    let live = true;
    let timer = 0;
    const load = () =>
      call<T>(path).then(
        (data) => {
          if (!live) return;
          set({ path, data });
          if (keep.current?.(data)) timer = window.setTimeout(load, 1200);
        },
        (e: Error) => live && set((old) => ({ path, data: old.path === path ? old.data : undefined, error: e.message })),
      );
    load();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [path, turn]);
  const reload = useCallback(() => setTurn((t) => t + 1), []);
  const fresh = state.path === path;
  return { data: fresh ? state.data : undefined, error: fresh ? state.error : undefined, reload, set: (data: T) => set({ path, data }) };
}

export const signed = (v: number, digits = 2) => {
  const size = Math.abs(v).toFixed(digits);
  return Number(size) === 0 ? size : `${v < 0 ? "−" : "+"}${size}`;
};
export const day = (iso: string, withYear = true) =>
  new Date(iso.length === 10 ? `${iso}T12:00:00` : iso).toLocaleDateString("en-US", { month: "short", day: "numeric", year: withYear ? "numeric" : undefined });
export const monthName = (yyyymm: number) => new Date(Math.floor(yyyymm / 100), (yyyymm % 100) - 1, 15).toLocaleDateString("en-US", { month: "long", year: "numeric" });
