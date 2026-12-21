"use client";

import { useResource } from "@evinvest/api/react";
import { scope } from "@evinvest/i18n";
import { useSyncExternalStore } from "react";

import { inScope, useGmails, useScope } from "@/entities/gmb";
import { type Query, useMapView, useStudied } from "@/features/placement-overlay";
import { api, sites } from "@/shared/api";
import type { components } from "@/shared/api/services/sites";

export const coverageKeys = scope("coverage");

export type Calendar = components["schemas"]["Calendar"];
export type Member = components["schemas"]["CalendarWorker"];
export type LeadArea = components["schemas"]["LeadArea"];

/** The leads' window: the last 90 UTC days, today in. */
export const DAYS = 90;

/** A postal code of the drawn study: its communes, outline, demand. */
export type Code = { code: string; names: readonly string[]; rings: readonly (readonly number[])[][]; demand: number | null };

/** The outline's GBPs, as sites' `gmb` takes them; undefined: no outline narrows, so neither does sites. */
export function useSelected(): { status: "loading" } | { status: "ok"; gmb: string | undefined } {
  const scope = useScope();
  const gmails = useGmails();
  const scoped = scope.gmails !== null || scope.categories !== null || scope.brands !== null;
  if (!scoped) return { status: "ok", gmb: undefined };
  if (gmails.status !== "ok") return { status: "loading" };
  return { status: "ok", gmb: gmails.data.gmbs.filter((b) => inScope(b, scope)).map((b) => b.id).join(",") };
}

function lastDays(): { from: string; to: string } {
  const to = new Date();
  const from = new Date(to.getTime() - (DAYS - 1) * 86_400_000);
  return { from: from.toISOString().slice(0, 10), to: to.toISOString().slice(0, 10) };
}

/** The outline's calendars and their leads by postal code over the last 90 days, through sites. */
export function useCalendars(gmb: string | undefined) {
  const calendars = useResource(sites, "/calendars", { params: { query: { ...(gmb !== undefined && { gmb }) } } });
  const areas = useResource(sites, "/coverage", { params: { query: { ...lastDays(), ...(gmb !== undefined && { gmb }) } } });
  return { calendars, areas };
}

/** The postal codes of the study drawn on the map: none while no area is picked. */
export type Codes = { status: "none" } | { status: "loading" } | { status: "error"; message: string } | { status: "ok"; codes: readonly Code[] };

/** What the map draws, asked for its postal codes; null while no area is picked. */
export function useDrawn(): Query | null {
  const studied = useStudied(useMapView());
  return studied.status === "ok" ? studied.drawn : null;
}

type Read = ReturnType<typeof useAreaPostal>;

export function useAreaPostal(q: Extract<Query, { area: string }>) {
  return useResource(api, "/placement/study/postal", { params: { query: q } });
}

export function usePublishedPostal(sha: string) {
  return useResource(api, "/placement/studies/{sha}/postal", { params: { path: { sha } } });
}

export function codesOfRead(read: Read): Codes {
  if (read.status === "error") return { status: "error", message: read.failure.error };
  if (read.status !== "ok") return { status: "loading" };
  return { status: "ok", codes: read.data.areas.map((a) => ({ code: a.code, names: a.communes.map((c) => c.name), rings: a.rings, demand: a.demand ?? null })) };
}

/** Who of `members` covers `code`: the active ones whose coverage is all, or names it. */
export function coverers(members: readonly Member[], code: string, draft?: Draft): Member[] {
  return members.filter((m) => m.active && (draft !== undefined && draft.worker === m.worker_id ? draft.codes === "all" || draft.codes.has(code) : m.coverage === "all" || m.coverage.includes(code)));
}

/** A worker's area as it is being edited on the map: their codes, or every one. */
export type Draft = { calendar: number; worker: number; codes: "all" | ReadonlySet<string> };

let draft: Draft | null = null;
const listeners = new Set<() => void>();

export function setDraft(next: Draft | null): void {
  draft = next;
  for (const l of listeners) l();
}

export function useDraft(): Draft | null {
  return useSyncExternalStore(
    (on) => {
      listeners.add(on);
      return () => listeners.delete(on);
    },
    () => draft,
    () => null,
  );
}

/** `code` in or out of the draft's codes; a draft of every code takes none. */
export function toggle(code: string): void {
  if (draft === null) throw new Error("coverage: a code toggled with no area edited");
  if (draft.codes === "all") return;
  const codes = new Set(draft.codes);
  if (!codes.delete(code)) codes.add(code);
  setDraft({ ...draft, codes });
}

/** `m`'s coverage as a draft starts from it. */
export const codesOf = (m: Member): Draft["codes"] => (m.coverage === "all" ? "all" : new Set(m.coverage));
