"use client";

import { Button, Input, NativeSelect, NativeSelectOption, Skeleton, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { ChevronLeft } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import { ok, sites } from "@/shared/api";
import { setHome, useHome } from "@/shared/lib/location";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

import { type Calendar, type Code, type Codes, type Draft, type LeadArea, type Member, DAYS, codesOf, codesOfRead, coverageKeys as k, coverers, setDraft, toggle, useAreaPostal, useCalendars, useDraft, useDrawn, usePublishedPostal, useSelected } from "../model/coverage";
import { CoverageLayer } from "./coverage-layer";

/** Where in the coverage window: a calendar of the outline's (none: the first), and the worker whose area is edited. */
export type CoverageAt = { calendar: number | null; edit: number | null };

type Read = { calendars: readonly Calendar[]; calendar: Calendar; areas: readonly LeadArea[]; codes: Codes; reload: () => void };

/** The outline's calendars, the one at `at`, its leads by code and the drawn study's codes; or why not yet. */
function Covered({ at, children }: { at: CoverageAt; children: (r: Read) => ReactNode }) {
  const selected = useSelected();
  if (selected.status !== "ok") return <Skeleton className="m-4 h-40" />;
  return (
    <OfSelection gmb={selected.gmb} at={at}>
      {children}
    </OfSelection>
  );
}

function OfSelection({ gmb, at, children }: { gmb: string | undefined; at: CoverageAt; children: (r: Read) => ReactNode }) {
  const t = useT();
  const { calendars, areas } = useCalendars(gmb);
  const home = useHome();
  if (calendars.status === "error") return <Note tone="error">{calendars.failure.error}</Note>;
  if (areas.status === "error") return <Note tone="error">{areas.failure.error}</Note>;
  if (calendars.status !== "ok" || areas.status !== "ok") return <Skeleton className="m-4 h-40" />;
  const list = calendars.data.calendars;
  if (list.length === 0) return <Note>{t(k.none, "No calendar holds a place of the GBPs in the outline.")}</Note>;
  const calendar = at.calendar === null ? list[0]! : list.find((c) => c.id === at.calendar);
  if (calendar === undefined) return <Note tone="warn">{t(k.gone, "Calendar {id} holds no place of the GBPs in the outline.", { id: at.calendar! })}</Note>;
  const leads = areas.data.calendars.find((c) => c.calendar_id === calendar.id)?.areas ?? [];
  const read = (codes: Codes) => children({ calendars: list, calendar, areas: leads, codes, reload: calendars.reload });
  return home === null ? read({ status: "none" }) : <Drawn>{read}</Drawn>;
}

/** Only Home has a map whose study is drawn; off it the window has no codes to cover. */
function Drawn({ children }: { children: (c: Codes) => ReactNode }) {
  const drawn = useDrawn();
  if (drawn === null) return children({ status: "none" });
  return "sha" in drawn ? <Published sha={drawn.sha}>{children}</Published> : <OfArea q={drawn}>{children}</OfArea>;
}

function OfArea({ q, children }: { q: Parameters<typeof useAreaPostal>[0]; children: (c: Codes) => ReactNode }) {
  return children(codesOfRead(useAreaPostal(q)));
}

function Published({ sha, children }: { sha: string; children: (c: Codes) => ReactNode }) {
  return children(codesOfRead(usePublishedPostal(sha)));
}

/** The window's calendar drawn on the map while it is shown over it. */
export function CoverageMap({ map }: { map: google.maps.Map }) {
  const home = useHome();
  const draft = useDraft();
  if (home?.coverage === undefined) return null;
  const at: CoverageAt = { calendar: home.coverage === "" ? null : Number(home.coverage), edit: home.coverage_edit ?? null };
  return <Covered at={at}>{(r) => r.codes.status === "ok" && <CoverageLayer map={map} codes={r.codes.codes} members={r.calendar.workers} draft={draft?.calendar === r.calendar.id ? draft : null} />}</Covered>;
}

export function CoverageWindow({ at }: { at: CoverageAt }) {
  return <Covered at={at}>{(r) => (at.edit === null ? <Summary r={r} /> : <Editor key={`${r.calendar.id}:${at.edit}`} r={r} worker={at.edit} />)}</Covered>;
}

const fmt = (d: number) => (d >= 10 ? String(Math.round(d)) : d.toFixed(1));
const pct = (n: number, of: number) => (of === 0 ? "–" : `${Math.round((100 * n) / of)}%`);
const DOTS = ["bg-accent-warn", "bg-positive", "bg-accent-info", "bg-primary", "bg-accent-error"] as const;

/** The demand of `codes` by how many of `members` cover each. */
function standing(codes: readonly Code[], members: readonly Member[], draft?: Draft) {
  const by = codes.map((c) => ({ c, by: coverers(members, c.code, draft) }));
  const sum = (f: (n: number) => boolean) => by.filter((x) => f(x.by.length)).reduce((a, x) => a + (x.c.demand ?? 0), 0);
  return { by, total: sum(() => true), more: sum((n) => n >= 2), one: sum((n) => n === 1), none: sum((n) => n === 0) };
}

const covering = (m: Member, code: string) => m.coverage === "all" || m.coverage.includes(code);

function edit(calendar: number, worker: number | null) {
  setHome({ coverage: String(calendar), coverage_edit: worker ?? undefined });
}

function Summary({ r }: { r: Read }) {
  const t = useT();
  const members = r.calendar.workers;
  const codes = r.codes.status === "ok" ? r.codes.codes : [];
  const s = standing(codes, members);
  const leadsOf = (code: string) => r.areas.find((a) => a.postal_code === code);
  const nobody = s.by.filter((x) => x.by.length === 0).toSorted((a, b) => (b.c.demand ?? 0) - (a.c.demand ?? 0));
  const priced = codes.some((c) => c.demand !== null);
  return (
    <div className="flex flex-col gap-3 p-3 text-body-s">
      <CalendarPicker r={r} />
      <CodesNote codes={r.codes} />
      {r.codes.status === "ok" && priced && (
        <div className="flex flex-col gap-1.5 rounded-control border border-border p-3">
          <p>
            <span className="text-h3 font-semibold">{pct(s.more + s.one, s.total)}</span> {t(k.share, "of demand has someone")}
          </p>
          <p className="text-caption text-ink-soft">{t(k.shareOf, "{n} of {total} demand over {codes} codes", { n: fmt(s.more + s.one), total: fmt(s.total), codes: codes.length })}</p>
          <div className="flex h-2 overflow-hidden rounded-full bg-hover">
            <span className="bg-ink-mid" style={{ width: pct(s.more, s.total) }} />
            <span className="bg-accent-warn" style={{ width: pct(s.one, s.total) }} />
            <span className="bg-accent-error" style={{ width: pct(s.none, s.total) }} />
          </div>
          <p className="flex gap-3 font-mono text-caption">
            <span>{t(k.more, "two or more {n}", { n: fmt(s.more) })}</span>
            <span className="text-accent-warn">{t(k.one, "one {n}", { n: fmt(s.one) })}</span>
            <span className="text-accent-error">{t(k.nobody, "nobody {n}", { n: fmt(s.none) })}</span>
          </p>
        </div>
      )}
      <Heading>{t(k.workers, "Workers' areas · click one to edit it")}</Heading>
      {members.length === 0 && <Note>{t(k.noWorkers, "No worker is in this calendar yet.")}</Note>}
      {members.map((m, i) => {
        const theirs = codes.filter((c) => covering(m, c.code));
        return (
          <button key={m.worker_id} type="button" disabled={!r.calendar.can_edit} onClick={() => edit(r.calendar.id, m.worker_id)} className={cn("flex items-center gap-2 rounded-control px-1 py-1 text-left hover:bg-hover", !m.active && "text-ink-soft")}>
            <span className={cn("size-2 shrink-0 rounded-full", DOTS[i % DOTS.length], !m.active && "opacity-40")} />
            <span className="flex-1 truncate">{m.name}</span>
            <span className="text-caption text-ink-soft">{m.coverage === "all" ? t(k.allCodes, "all codes") : t(k.codes, "{n} codes", { n: m.coverage.length })}{!m.active && ` · ${t(k.inactive, "inactive")}`}</span>
            {priced && <span className="w-12 text-right font-mono tabular-nums">{fmt(theirs.reduce((a, c) => a + (c.demand ?? 0), 0))}</span>}
          </button>
        );
      })}
      {r.codes.status === "ok" && (
        <>
          <Heading>{t(k.uncovered, "Nobody covers · {n} codes · by demand", { n: nobody.length })}</Heading>
          <div className="flex flex-col gap-1">
            <div className="flex items-center gap-3 text-caption text-ink-soft">
              <span className="flex-1">{t(k.code, "Code")}</span>
              <span className="w-14 text-right">{t(k.demand, "Demand")}</span>
              <span className="w-24 text-right">{t(k.leads, "Leads {days} d", { days: DAYS })}</span>
              <span className="w-24" />
            </div>
            {nobody.map(({ c }) => {
              const leads = leadsOf(c.code);
              return (
                <div key={c.code} className="flex items-center gap-3">
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="font-mono text-accent-error">{c.code}</span>
                    <span className="truncate text-caption text-ink-soft">{c.names.join(", ")}</span>
                  </span>
                  <span className="w-14 text-right font-mono tabular-nums">{c.demand === null ? "–" : fmt(c.demand)}</span>
                  <span className="w-24 text-right font-mono text-caption tabular-nums">{leads === undefined ? "0" : t(k.leadsDone, "{n} · {done} done", { n: leads.leads, done: leads.completed })}</span>
                  <span className="w-24">
                    <Offer r={r} code={c.code} />
                  </span>
                </div>
              );
            })}
          </div>
          <p className="text-caption text-ink-soft">{t(k.leadsNote, "Leads: those of the last {days} days whose request said the code.", { days: DAYS })}</p>
        </>
      )}
    </div>
  );
}

/** A worker of the calendar offered the code: their area edited with it added. */
function Offer({ r, code }: { r: Read; code: string }) {
  const t = useT();
  const active = r.calendar.workers.filter((m) => m.active && m.coverage !== "all");
  if (!r.calendar.can_edit || active.length === 0) return <span />;
  return (
    <NativeSelect
      size="sm"
      value=""
      aria-label={t(k.offer, "Offer ›")}
      onChange={(e) => {
        const m = active.find((w) => String(w.worker_id) === e.currentTarget.value)!;
        setDraft({ calendar: r.calendar.id, worker: m.worker_id, codes: new Set([...(codesOf(m) as ReadonlySet<string>), code]) });
        edit(r.calendar.id, m.worker_id);
      }}
    >
      <NativeSelectOption value="">{t(k.offer, "Offer ›")}</NativeSelectOption>
      {active.map((m) => (
        <NativeSelectOption key={m.worker_id} value={String(m.worker_id)}>
          {m.name}
        </NativeSelectOption>
      ))}
    </NativeSelect>
  );
}

function CalendarPicker({ r }: { r: Read }) {
  if (r.calendars.length === 1) return <p className="font-medium">{r.calendar.name}</p>;
  return (
    <NativeSelect size="sm" value={String(r.calendar.id)} onChange={(e) => setHome({ coverage: e.currentTarget.value, coverage_edit: undefined })}>
      {r.calendars.map((c) => (
        <NativeSelectOption key={c.id} value={String(c.id)}>
          {c.name}
        </NativeSelectOption>
      ))}
    </NativeSelect>
  );
}

function CodesNote({ codes }: { codes: Codes }) {
  const t = useT();
  if (codes.status === "none") return <Note tone="warn">{t(k.noStudy, "Pick a study's area in the Map panel: its postal codes and their demand are drawn here.")}</Note>;
  if (codes.status === "error") return <Note tone="warn">{codes.message}</Note>;
  if (codes.status === "loading") return <Skeleton className="h-16" />;
  if (!codes.codes.some((c) => c.demand !== null)) return <Note>{t(k.noDemand, "The study drawn has no demand: pick a category's study to weigh the codes.")}</Note>;
  return null;
}

/** A worker's area edited: its codes, what saving it would change, and the save. */
function Editor({ r, worker }: { r: Read; worker: number }) {
  const t = useT();
  const member = r.calendar.workers.find((m) => m.worker_id === worker);
  const draft = useDraft();
  const [typed, setTyped] = useState("");
  const [saving, setSaving] = useState(false);
  const stale = member !== undefined && (draft === null || draft.calendar !== r.calendar.id || draft.worker !== worker);
  useEffect(() => {
    if (stale) setDraft({ calendar: r.calendar.id, worker, codes: codesOf(member) });
  }, [stale, member, r.calendar.id, worker]);
  useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && (setDraft(null), edit(r.calendar.id, null));
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [r.calendar.id]);
  if (member === undefined) return <Note tone="warn">{t(k.noMember, "Worker {id} is not in this calendar.", { id: worker })}</Note>;
  if (stale || draft === null) return null;
  const codes = r.codes.status === "ok" ? r.codes.codes : [];
  const before = standing(codes, r.calendar.workers);
  const after = standing(codes, r.calendar.workers, draft);
  const was = codesOf(member);
  const mine = (s: ReturnType<typeof standing>) => s.by.filter((x) => x.by.some((m) => m.worker_id === worker)).reduce((a, x) => a + (x.c.demand ?? 0), 0);
  const all = draft.codes === "all";
  const shown = all ? [] : [...new Set([...(was === "all" ? [] : was), ...draft.codes])].sort();
  const changed = all || was === "all" ? [] : shown.filter((c) => was.has(c) !== (draft.codes as ReadonlySet<string>).has(c));
  const count = (s: ReturnType<typeof standing>, code: string) => s.by.find((x) => x.c.code === code)?.by;
  const left = changed.flatMap((c) => {
    const b = count(before, c);
    const a = count(after, c);
    return b !== undefined && a !== undefined && b.length >= 2 && a.length === 1 ? [{ code: c, with: a[0]!.name }] : [];
  });
  const close = () => {
    setDraft(null);
    edit(r.calendar.id, null);
  };
  const save = async () => {
    setSaving(true);
    try {
      const { hours, time_off, active, priority_bp, updated_at } = member;
      await ok(sites.PUT("/calendars/{id}/workers/{worker}", { params: { path: { id: r.calendar.id, worker } }, body: { hours, time_off, active, priority_bp, coverage: draft.codes === "all" ? "all" : [...draft.codes].sort(), expected_updated_at: updated_at } }));
      r.reload();
      close();
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setSaving(false);
    }
  };
  return (
    <div className="flex flex-col gap-3 p-3 text-body-s">
      <div className="flex items-center gap-2">
        <button type="button" onClick={close} aria-label={t(k.back, "Back")} className="rounded-control p-0.5 hover:bg-hover">
          <ChevronLeft className="size-4" />
        </button>
        <span className="flex-1 font-medium">{member.name}</span>
        <span className="text-caption text-ink-soft">{r.calendar.name}</span>
      </div>
      <div className="flex items-center gap-2">
        <span className="flex-1 text-ink-mid">{t(k.covers, "Covers")}</span>
        <ToggleGroup
          type="single"
          size="sm"
          value={all ? "all" : "these"}
          onValueChange={(v) => v !== "" && setDraft({ ...draft, codes: v === "all" ? "all" : was === "all" ? new Set() : new Set(was) })}
        >
          <ToggleGroupItem value="these">{t(k.these, "These codes")}</ToggleGroupItem>
          <ToggleGroupItem value="all">{t(k.everyCode, "All codes")}</ToggleGroupItem>
        </ToggleGroup>
      </div>
      {!all && (
        <div className="flex flex-wrap gap-1.5">
          {shown.map((c) => {
            const on = (draft.codes as ReadonlySet<string>).has(c);
            const had = was !== "all" && was.has(c);
            return (
              <button
                key={c}
                type="button"
                onClick={() => toggle(c)}
                className={cn("rounded-control border px-2 py-0.5 font-mono text-caption", on && had && "border-border", on && !had && "border-positive text-positive", !on && "border-accent-error text-accent-error line-through")}
              >
                {on && !had ? `+ ${c}` : c}
              </button>
            );
          })}
          <Input
            size="sm"
            className="w-36 font-mono"
            placeholder={t(k.type, "type a code…")}
            value={typed}
            onChange={(e) => setTyped(e.currentTarget.value.trim())}
            onKeyDown={(e) => {
              if (e.key !== "Enter" || !/^[0-9]{5}$/.test(typed)) return;
              if (!(draft.codes as ReadonlySet<string>).has(typed)) toggle(typed);
              setTyped("");
            }}
          />
        </div>
      )}
      <Heading>{t(k.ifSaved, "If saved")}</Heading>
      <dl className="flex flex-col gap-1.5">
        <Row label={t(k.theirDemand, "{name}'s demand", { name: member.name })} value={`${fmt(mine(before))} → ${fmt(mine(after))}`} />
        <Row label={t(k.withSomeone, "Calendar's demand with someone")} value={`${pct(before.more + before.one, before.total)} → ${pct(after.more + after.one, after.total)}`} />
        {changed.map((c) => {
          const b = count(before, c);
          const a = count(after, c);
          const n = (x: Member[] | undefined) => (x === undefined ? "?" : x.length === 0 ? t(k.nobodyWord, "nobody") : String(x.length));
          const name = codes.find((x) => x.code === c)?.names[0];
          const leads = r.areas.find((x) => x.postal_code === c);
          return [
            <Row key={c} label={name === undefined ? c : `${c} ${name}`} value={`${n(b)} → ${n(a)}${a?.length === 1 ? ` (${a[0]!.name})` : ""}`} tone={a?.length === 0 ? "error" : a?.length === 1 ? "warn" : "ok"} />,
            ...((draft.codes as ReadonlySet<string>).has(c) ? [<Row key={`${c}l`} label={t(k.leadsFrom, "Leads from {code}, last {days} d", { code: c, days: DAYS })} value={leads === undefined ? "0" : t(k.leadsDone, "{n} · {done} done", { n: leads.leads, done: leads.completed })} />] : []),
          ];
        })}
      </dl>
      {left.map((l) => (
        <p key={l.code} className="rounded-control border border-accent-warn/40 bg-accent-warn/10 px-2 py-1.5 text-accent-warn">
          {t(k.leftOne, "{code} left with one worker: its picks stop comparing {name} with anyone.", { code: l.code, name: l.with })}
        </p>
      ))}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" size="sm" onClick={close}>
          {t(k.cancel, "Cancel")}
        </Button>
        <Button size="sm" disabled={saving || (!all && was !== "all" && changed.length === 0) || (all && was === "all")} onClick={() => void save()}>
          {t(k.save, "Save area")}
        </Button>
      </div>
    </div>
  );
}

function Row({ label, value, tone }: { label: string; value: string; tone?: "ok" | "warn" | "error" }) {
  return (
    <div className="flex items-center gap-3">
      <dt className="flex-1 truncate text-ink-mid">{label}</dt>
      <dd className={cn("text-right font-mono tabular-nums", tone === "ok" && "text-positive", tone === "warn" && "text-accent-warn", tone === "error" && "text-accent-error")}>{value}</dd>
    </div>
  );
}

function Heading({ children }: { children: ReactNode }) {
  return <p className="pt-1 font-mono text-caption tracking-wide text-ink-soft uppercase">{children}</p>;
}

function Note({ children, tone }: { children: ReactNode; tone?: "warn" | "error" }) {
  return <p className={cn("px-1 text-ink-soft", tone === "warn" && "text-accent-warn", tone === "error" && "text-accent-error")}>{children}</p>;
}
