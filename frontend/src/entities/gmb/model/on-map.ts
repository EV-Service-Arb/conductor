"use client";

import { useSyncExternalStore } from "react";

import type { Gmb, LatLng } from "@/shared/api/schema";
import { type At, go, useAt, viewed } from "@/shared/lib/location";

import { shownAt, windowAt } from "./windows";

/** What the map and the outline beside it share about the GMBs. */
export interface OnMap {
  /** The located GMBs inside the map's viewport; `null` while no map is shown. */
  inView: ReadonlySet<number> | null;
  /** The GMB a pointer is on, in the outline or on the map. */
  hovered: number | null;
  /** The GMB whose point is being placed on the map by hand: until set or cancelled, the map left or not. */
  placing: number | null;
  /** A point being picked on the map: a click gives it to `onPick` and ends the picking, Escape ends it. */
  picking: { label: string; onPick: (at: LatLng) => void } | null;
  /** Where a draft is being started on the map. */
  drafting: LatLng | null;
  /** What an open form has picked, drawn numbered on the map. */
  marks: readonly LatLng[];
  /** The GMB the map is asked to go to, until it has. */
  focus: number | null;
  /** A map mode's hold on the GBPs' clicks (a kit's editor ticks them), until it lets go. */
  taking: ((gmb: Gmb) => void) | null;
  /** The shown kit's GBPs, once read. */
  kit: { slug: string; members: ReadonlySet<number> } | null;
}

const NONE: OnMap = { inView: null, hovered: null, placing: null, picking: null, drafting: null, marks: [], focus: null, taking: null, kit: null };
let state = NONE;
const listeners = new Set<() => void>();

const subscribe = (onChange: () => void) => {
  listeners.add(onChange);
  return () => listeners.delete(onChange);
};

/** `part` of it: a hover re-renders only what reads the hover. */
export function useOnMap<T>(part: (s: OnMap) => T): T {
  return useSyncExternalStore(subscribe, () => part(state), () => part(NONE));
}

export function setOnMap(change: Partial<OnMap>): void {
  state = { ...state, ...change };
  for (const l of listeners) l();
}

/** A draft started at a point marked on the map, unless a mode has the map: placing, picking, a kit's editor, an area drawn. */
export function draftAt(at: LatLng): void {
  const { at: here } = viewed();
  if (here.view !== "home") throw new Error(`the map marked on ${here.view}`);
  if (state.placing !== null || state.picking !== null || here.params.kit_edit === true || here.params.area === "") return;
  setOnMap({ drafting: at });
}

/** A click on GBP `g` from `at` shows it in what is looked at (docs/ARCHITECTURE.md, The outline): where it lands, and whether the map then goes to it. */
function landing(at: At, g: Gmb, s: OnMap): { to: At; focus: boolean } {
  const shown = shownAt(at);
  const k = shown?.key;
  const card = (from: At) => {
    const map = windowAt(null, false, from);
    return { view: "home", params: { ...(map.view === "home" && map.params), gmb: g.id } } as At;
  };
  const there = g.location !== null;
  if (k?.kind === "kit" && s.kit !== null && k.at.kit === s.kit.slug && s.kit.members.has(g.id)) {
    const inKit = { kind: "kit", at: { kit: k.at.kit, gmb: g.id } } as const;
    return k.at.gmb === g.id ? { to: windowAt(inKit, false, at), focus: there } : { to: windowAt(inKit, shown!.page, at), focus: false };
  }
  if (k?.kind === "gbp" && shown !== null) {
    if (k.gmb === g.id) return { to: card(at), focus: there };
    const tab = g.tabs.some((t) => t.tab === k.tab && t.closed === null) ? k.tab : g.tabs[0]!.tab;
    return { to: windowAt({ kind: "gbp", gmb: g.id, tab }, shown.page, at), focus: false };
  }
  if (at.view === "history" || at.view === "history_gbp") return { to: { view: "history_gbp", params: { gmb: g.id } }, focus: false };
  if (at.view.startsWith("review_archive")) return { to: { view: "review_archive.mine.gmb", params: { gmb: g.id } }, focus: false };
  if (at.view !== "home") return { to: card(at), focus: there };
  if (at.params.gmb === g.id) return { to: card(at), focus: there };
  return { to: { view: "home", params: { ...at.params, gmb: g.id } }, focus: false };
}

/** Where a click on a GBP lands, for its link: a new tab opens there. */
export function useGmbTo(): (g: Gmb) => At {
  const at = useAt();
  const kit = useOnMap((s) => s.kit);
  return (g) => landing(at, g, { ...state, kit }).to;
}

/** A GBP clicked, on the map or in the outline: a map mode holding the clicks takes it, else it is shown where `landing` says. */
export function clickGmb(g: Gmb): void {
  if (state.taking !== null) return state.taking(g);
  const at = viewed().at;
  const { to, focus } = landing(at, g, state);
  go(to, at.view === "home" && to.view === "home" ? "replace" : "push");
  if (focus) setOnMap({ focus: g.id });
}
