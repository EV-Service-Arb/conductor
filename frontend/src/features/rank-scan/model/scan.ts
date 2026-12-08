"use client";

import { scope } from "@evinvest/i18n";
import { useResource } from "@evinvest/api/react";
import { useSyncExternalStore } from "react";

import { api, ok } from "@/shared/api";
import type { LatLng, RankScan, RankScanQuote, Setup } from "@/shared/api/schema";
import type { Rank, ScanRead, ScanSetup } from "@/shared/placement_overlay/placement_overlay";

export const scanKeys = scope("rankScan");

export type { Setup };

export const useScans = (gmb: number) => useResource(api, "/gmbs/{id}/scans", { params: { path: { id: gmb } }, keep: true });
export const useScanRead = (id: number) => useResource(api, "/scans/{id}", { params: { path: { id } }, keep: true });
export const useScansUnderWay = () => useResource(api, "/scans", { keep: true });

export const quoteScan = (setup: Setup): Promise<RankScanQuote> => ok(api.POST("/scans/quote", { body: setup }));
export const startScan = (gmb: number, setup: Setup): Promise<RankScan> => ok(api.POST("/gmbs/{id}/scans", { params: { path: { id: gmb } }, body: setup }));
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
  | { kind: "read"; points: readonly LatLng[]; marks: readonly Mark[]; depth: number; numbers: boolean; selected: number | null; select: (point: number | null) => void };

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
