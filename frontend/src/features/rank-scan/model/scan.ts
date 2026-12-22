"use client";

import { scope } from "@evinvest/i18n";
import { useResource } from "@evinvest/api/react";
import { useSyncExternalStore } from "react";

import { go, useAt, viewed } from "@/shared/lib/location";
import type { useT } from "@/shared/i18n";

import { api, ok } from "@/shared/api";
import type { AnswerEngine, LatLng, Place, RankScanState, RankScan, RankScanBatch, RankScanBatchIn, RankScanQuote, RankScanSchedule, RankScanScheduleIn, Setup, Via } from "@/shared/api/schema";
import type { Rank, ScanRead, ScanSetup } from "@/shared/placement_overlay/placement_overlay";

export const scanKeys = scope("rankScan");

export const SCAN_STATE = {
  queued: (t) => t(scanKeys.state.queued, "queued"),
  running: (t) => t(scanKeys.state.running, "running"),
  cancelled: (t) => t(scanKeys.state.cancelled, "cancelled"),
  failed: (t) => t(scanKeys.state.failed, "failed"),
  done: (t) => t(scanKeys.state.done, "done"),
  partial: (t) => t(scanKeys.state.partial, "partial"),
} satisfies Record<RankScanState, (t: ReturnType<typeof useT>) => string>;

export type { Setup, Via };

/** What a place is, as whoever described it names it. */
export const kindLabel = (p: Place): string | null => (p.kind === null ? null : "type" in p.kind ? p.kind.type.label : p.kind.category.label);

/** As each Via names itself. */
export const VIA_NAME: Record<Via, string> = { places: "Google Places", data_for_seo: "DataForSEO" };

/** As each AI engine names itself. */
export const ENGINE_NAME: Record<AnswerEngine["kind"], string> = { chat_gpt: "ChatGPT", gemini: "Gemini", perplexity: "Perplexity", ai_mode: "AI Mode", ai_overview: "AI Overview" };

export const useScans = (gmb: number) => useResource(api, "/gmbs/{id}/scans", { params: { path: { id: gmb } }, keep: true });
export const useScanRead = (id: number) => useResource(api, "/scans/{id}", { params: { path: { id } }, keep: true });
export const useScansUnderWay = () => useResource(api, "/scans", { keep: true });
export const useScanSources = () => useResource(api, "/scans/sources");
export const useScorecard = (gmb: number) => useResource(api, "/gmbs/{id}/scorecard", { params: { path: { id: gmb } } });
export const useBatch = (id: number) => useResource(api, "/scans/batches/{id}", { params: { path: { id } } });
export const useBatches = () => useResource(api, "/scans/batches");
export const startBatch = (body: RankScanBatchIn): Promise<RankScanBatch> => ok(api.POST("/scans/batches", { body }));
export const useSchedules = (gmb: number) => useResource(api, "/gmbs/{id}/schedules", { params: { path: { id: gmb } }, keep: true });
export const scheduleScan = (gmb: number, body: RankScanScheduleIn): Promise<RankScanSchedule> => ok(api.POST("/gmbs/{id}/schedules", { params: { path: { id: gmb } }, body }));
export const stopSchedule = (id: number): Promise<unknown> => ok(api.POST("/schedules/{id}/stop", { params: { path: { id } } }));

/** `via`: who answers a listing's scan; none for a Maps pack's. */
export const quoteScan = (setup: Setup, via: Via | null): Promise<RankScanQuote> => ok(api.POST("/scans/quote", { body: { setup, via } }));
export const startScan = (gmb: number, setup: Setup, via: Via | null): Promise<RankScan> => ok(api.POST("/gmbs/{id}/scans", { params: { path: { id: gmb } }, body: { setup, via } }));
export const stopScan = (id: number): Promise<unknown> => ok(api.POST("/scans/{id}/stop", { params: { path: { id } } }));
export const resumeScan = (id: number): Promise<unknown> => ok(api.POST("/scans/{id}/resume", { params: { path: { id } } }));

type Wasm = typeof import("@/shared/placement_overlay/placement_overlay");
let wasm: Promise<Wasm> | null = null;

/** gmaps_scan's own reading of a scan, as the conductor reads it: loaded once per page session. */
export function scanCode(): Promise<Wasm> {
  wasm ??= import("@/shared/placement_overlay/placement_overlay").then(async (w) => {
    await w.default();
    return w;
  });
  return wasm;
}

/** A setup checked, and its points: every one, those off included, by index. */
export async function pointsOf(setup: Setup): Promise<{ checked: ScanSetup; points: LatLng[] }> {
  const w = await scanCode();
  const checked = new w.ScanSetup(JSON.stringify(setup));
  const flat = checked.points();
  return { checked, points: Array.from({ length: flat.length / 2 }, (_, i) => ({ lat: flat[2 * i]!, lng: flat[2 * i + 1]! })) };
}

export async function readOf(read: unknown): Promise<ScanRead> {
  const w = await scanCode();
  return new w.ScanRead(JSON.stringify(read));
}

/** A point's mark: where it ranks, or why it has none. */
export type Mark = { rank: Rank } | "off" | "lacking" | "refused";

/** What the shell map draws of the scan open in a GBP's window: its points while it is set up, or its marks once run. */
export type ScanDraw =
  | { kind: "setup"; points: readonly LatLng[]; off: ReadonlySet<number>; center: LatLng; toggle: (point: number) => void; move: (center: LatLng) => void }
  | {
      kind: "read";
      points: readonly LatLng[];
      marks: readonly Mark[];
      depth: number;
      numbers: boolean;
      /** A rival's ranks, in the rivals' blue, not ours. */
      rival: boolean;
      /** Per point, the places it rose since the scan compared; none where either is unanswered. */
      moved: readonly (number | null)[] | null;
      heat: boolean;
      /** A chip each, on the quadrant's middle. */
      quadrants: readonly { at: LatLng; label: string }[];
      selected: number | null;
      select: (point: number | null) => void;
    };

let drawn: ScanDraw | null = null;
const listeners = new Set<() => void>();
const subscribe = (onChange: () => void) => {
  listeners.add(onChange);
  return () => listeners.delete(onChange);
};

export const useScanDraw = (): ScanDraw | null => useSyncExternalStore(subscribe, () => drawn, () => null);

export function drawScan(d: ScanDraw | null): void {
  drawn = d;
  for (const l of listeners) l();
}

/** A rank's band, best first: 1–3, 4–10, 11 to the depth, past it. */
export function band(rank: Rank): 0 | 1 | 2 | 3 {
  if (rank === "Past") return 3;
  return rank.At <= 3 ? 0 : rank.At <= 10 ? 1 : 2;
}

/** The units a country reads distances in. */
export const milesIn = (country: string | null | undefined): boolean => country === "US";
export const M_PER_MI = 1609.344;

/** What the Ranking tab says in the URL: the scan read, the one compared, the point picked, the term, the rival drawn. */
export type ScanParams = { scan: number | null; vs: number | null; pt: number | null; term: number; rival: string | null };

export function useScanParams(): ScanParams {
  const at = useAt();
  const p = at.view === "home" || at.view === "gbp" ? at.params : null;
  return { scan: p?.scan ?? null, vs: p?.scan_vs ?? null, pt: p?.scan_pt ?? null, term: p?.scan_term ?? 0, rival: p?.scan_rival ?? null };
}

/** The Ranking tab's URL as `change` says, the rest kept. */
export function setScanParams(change: Partial<ScanParams>): void {
  const { at } = viewed();
  if (at.view !== "home" && at.view !== "gbp") throw new Error(`a scan's params set on ${at.view}`);
  const now = { scan: at.params.scan ?? null, vs: at.params.scan_vs ?? null, pt: at.params.scan_pt ?? null, term: at.params.scan_term ?? 0, rival: at.params.scan_rival ?? null, ...change };
  const params = { ...at.params, scan: now.scan ?? undefined, scan_vs: now.vs ?? undefined, scan_pt: now.pt ?? undefined, scan_term: now.term === 0 ? undefined : now.term, scan_rival: now.rival ?? undefined };
  go({ view: at.view, params } as typeof at, "replace");
}

const EARTH_M = 6_371_008.8;
/** Metres along the ground. */
export function metresBetween(a: LatLng, b: LatLng): number {
  const r = (d: number) => (d * Math.PI) / 180;
  const h = Math.sin(r(b.lat - a.lat) / 2) ** 2 + Math.cos(r(a.lat)) * Math.cos(r(b.lat)) * Math.sin(r(b.lng - a.lng) / 2) ** 2;
  return 2 * EARTH_M * Math.asin(Math.sqrt(h));
}
