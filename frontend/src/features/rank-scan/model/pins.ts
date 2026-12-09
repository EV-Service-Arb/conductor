"use client";

import { useSyncExternalStore } from "react";

import type { Setup, Via } from "@/shared/api/schema";

/** A setup pinned to the hotbar, of the Via its runs are bought of, re-run in one press: this browser's, as the hotbar's own layout is. */
export type Pin = { gmb: number; name: string; setup: Setup; via: Via | null };

/** Its setups are of the Setup a listing's scan names its Via beside: those pinned before are another shape. */
const KEY = "rank-scan-pins-via";
const listeners = new Set<() => void>();
let cached: { raw: string | null; pins: readonly Pin[] } = { raw: null, pins: [] };

function read(): readonly Pin[] {
  const raw = localStorage.getItem(KEY);
  if (raw !== cached.raw) cached = { raw, pins: raw === null ? [] : (JSON.parse(raw) as Pin[]) };
  return cached.pins;
}

export const usePins = (): readonly Pin[] =>
  useSyncExternalStore(
    (l) => (listeners.add(l), () => listeners.delete(l)),
    read,
    () => [],
  );

const same = (a: Pin, b: Pin) => a.gmb === b.gmb && a.via === b.via && JSON.stringify(a.setup) === JSON.stringify(b.setup);

export function togglePin(pin: Pin): void {
  const pins = read();
  const next = pins.some((p) => same(p, pin)) ? pins.filter((p) => !same(p, pin)) : [...pins, pin];
  if (next.length === 0) localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, JSON.stringify(next));
  for (const l of listeners) l();
}

export const isPinned = (pins: readonly Pin[], pin: Pin): boolean => pins.some((p) => same(p, pin));
