"use client";

import { Button, toast, NativeSelect, NativeSelectOption, Skeleton, Slider, Toggle, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { type KeyboardEvent, useEffect, useMemo, useState } from "react";

import { syncGmb, useGmails } from "@/entities/gmb";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import type { Gmb, LatLng, RankScan, RankScanRead, Place } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatDistance } from "@/shared/lib/format";
import type { Cited, Figures, Quadrant, ScanRead } from "@/shared/placement_overlay/placement_overlay";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

import { type Pin, isPinned, togglePin, usePins } from "../model/pins";
import { Actions } from "./actions";
import { timelapse } from "./timelapse";
import { ENGINE_NAME, type Mark, VIA_NAME, drawScan, kindLabel, metresBetween, pointsOf, readOf, resumeScan, SCAN_STATE, scanKeys, setScanParams, startScan, stopScan, useScanParams, useScanRead } from "../model/scan";

type Loaded = { data: RankScanRead; code: ScanRead; points: LatLng[] };

/** The study shown on the map (`shown`, by identity), and its pressure under points. */
export type Study = { shown: unknown; pressureAt: (points: readonly LatLng[]) => Promise<number[] | null> };

/** A scan's read, its code and its points, once each has loaded. */
function useLoaded(id: number): { loaded: Loaded | null; read: ReturnType<typeof useScanRead> } {
  const t = useT();
  const read = useScanRead(id);
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const data = read.status !== "ok" ? null : read.data;
  const key = data === null ? "" : `${data.scan.id} ${data.scan.cells} ${data.scan.state} ${data.read.places.length}`;
  useEffect(() => {
    if (data === null) return;
    let live = true;
    Promise.all([readOf(data.read), pointsOf(data.read.setup)]).then(
      ([code, { points }]) => live && setLoaded({ data, code, points }),
      (e: unknown) => live && notifyFailure(e, t),
    );
    return () => {
      live = false;
    };
    // `key` is what changes as it runs
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  return { loaded: loaded?.data.scan.id !== id ? null : loaded, read };
}

/**
 * Scan `id` of `gmb` as it reads: its marks on the map for the term picked, filling as its points answer; a point's
 * ordering, walked by the arrow keys; its figures against the scan compared, and the points it rose or fell at; its
 * rivals, one drawn in blue; its quadrants; what to check when it is found nowhere. `list` is the GBP's scans.
 */
export function ScanView({ id, gmb, list, study }: { id: number; gmb: Gmb; list: readonly RankScan[]; study: Study | null }) {
  const t = useT();
  const button = useButtonSize();
  const params = useScanParams();
  const { loaded, read } = useLoaded(id);
  const [lifted, setLifted] = useState<Loaded | null>(null);
  const then = params.vs !== null && lifted?.data.scan.id === params.vs ? lifted : null;
  const self = list.find((x) => x.id === id) ?? null;
  const twin = self === null ? null : (list.find((x) => x.setup.source.kind !== self.setup.source.kind && ![x, self].some((y) => y.setup.source.kind === "answers") && sameGrid(x.setup, self.setup) && x.cells > 0) ?? null);

  const [numbers, setNumbers] = useState(true);
  const [heat, setHeat] = useState(false);
  const [sort, setSort] = useState<"solv" | "atrp" | "found">("solv");
  const [recording, setRecording] = useState(false);
  const [pressure, setPressure] = useState<{ of: unknown; at: Float64Array } | null>(null);
  useEffect(() => {
    if (loaded === null || study === null) return;
    let live = true;
    study.pressureAt(loaded.points).then(
      (p) => live && setPressure(p === null ? null : { of: study.shown, at: Float64Array.from(p) }),
      (e: unknown) => live && notifyFailure(e, t),
    );
    return () => {
      live = false;
    };
  }, [loaded, study, t]);
  const under = study !== null && pressure !== null && pressure.of === study.shown ? pressure.at : null;

  const s = loaded?.data.read.setup ?? null;
  const target = s?.target?.place_id ?? null;
  const term = s === null ? 0 : Math.min(params.term, s.terms.length - 1);
  const terms = useMemo(() => (s === null ? new Uint32Array() : Uint32Array.from(s.terms.map((_, i) => i))), [s]);
  const incomparable = useMemo(() => {
    if (loaded === null || then === null) return null;
    try {
      loaded.code.moved(then.code, target ?? "", s!.terms[term]!);
      return null;
    } catch (e) {
      return e instanceof Error ? e.message : String(e);
    }
  }, [loaded, then, target, s, term]);

  const shownId = params.rival ?? target;
  useEffect(() => {
    if (loaded === null || s === null || shownId === null) return;
    const ranks = loaded.code.ranks(shownId, term);
    const refused = new Set(loaded.data.refused.filter((r) => r.term === term).map((r) => r.point));
    const off = new Set(s.off);
    const marks: Mark[] = ranks.map((r, i) => (off.has(i) ? "off" : refused.has(i) ? "refused" : r === null ? "lacking" : { rank: r }));
    const moved = then !== null && incomparable === null && params.rival === null ? loaded.code.moved(then.code, shownId, s.terms[term]!) : null;
    const quads = params.rival !== null || target === null ? [] : (loaded.code.quadrants(target, terms, under) as Quadrant[]);
    drawScan({
      kind: "read",
      points: loaded.points,
      marks,
      depth: s.depth,
      numbers,
      rival: params.rival !== null,
      moved,
      heat,
      quadrants: quads.map((q) => ({ at: middle(loaded.points, s.shape, q.corner), label: chip(q, t) })),
      selected: params.pt,
      select: (pt) => setScanParams({ pt }),
    });
  }, [loaded, then, s, term, shownId, numbers, heat, params.pt, params.rival, incomparable, target, terms, t, under]);
  useEffect(() => () => drawScan(null), []);

  if (read.status === "error") return <ErrorState failure={read.failure} onRetry={read.reload} />;
  if (read.status === "loading" || loaded === null || s === null) return <Skeleton className="h-24" />;
  const { scan } = loaded.data;
  const fig = target === null ? null : (loaded.code.figures(target, terms) as Figures);
  const was = then === null || target === null ? null : (then.code.figures(target, Uint32Array.from(then.data.read.setup.terms.map((_, i) => i))) as Figures);
  const same = list.filter((x) => x.setup_id === scan.setup_id).toReversed();
  const earlier = list.filter((x) => x.id !== scan.id && x.started_at < scan.started_at);
  const byId = new Map(loaded.data.read.places.map((p) => [p.id, p]));
  const label = (x: string) => loaded.code.label(x) ?? x;
  const answers = s.source.kind === "answers" ? s.source : null;
  const rivals = (loaded.code.rivals(terms) as [string, Figures][]).toSorted(([, a], [, b]) =>
    sort === "solv" ? (b.solv ?? 0) - (a.solv ?? 0) : sort === "atrp" ? (a.atrp ?? 999) - (b.atrp ?? 999) : b.found - a.found,
  );

  const walk = (e: KeyboardEvent) => {
    if (params.pt === null) return;
    const step = s.shape.kind === "square" ? s.shape.side : 1;
    const to = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -step, ArrowDown: step }[e.key];
    if (e.key === "Escape") return setScanParams({ pt: null });
    if (to === undefined) return;
    e.preventDefault();
    const next = params.pt + to;
    if (next >= 0 && next < loaded.points.length) setScanParams({ pt: next });
  };

  return (
    <div className="flex flex-col gap-3 outline-none" tabIndex={-1} onKeyDown={walk}>
      {params.vs !== null && <Lift id={params.vs} set={setLifted} />}
      <State scan={scan} button={button} pin={{ gmb: gmb.id, name: gmb.name, setup: scan.setup, via: scan.via }} rerun={() => startScan(gmb.id, scan.setup, scan.via).then((n) => setScanParams({ scan: n.id, vs: scan.id, pt: null }), (e: unknown) => notifyFailure(e, t))} />
      <div className="flex flex-wrap items-center gap-2">
        {s.terms.length > 1 && (
          <ToggleGroup type="single" variant="outline" size="sm" value={String(term)} onValueChange={(v) => v !== "" && setScanParams({ term: Number(v) })} aria-label={t(scanKeys.term, "The term the map reads")}>
            {s.terms.map((x, i) => (
              <ToggleGroupItem key={x} value={String(i)}>
                {x}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        )}
        <Toggle size="sm" variant="outline" pressed={numbers} onPressedChange={setNumbers}>
          {t(scanKeys.numbers, "Numbers")}
        </Toggle>
        <Toggle size="sm" variant="outline" pressed={heat} onPressedChange={setHeat} title={t(scanKeys.heat.what, "The ranks between the points, as their neighbours read")}>
          {t(scanKeys.heat, "Heat")}
        </Toggle>
        {earlier.length > 0 && (
          <NativeSelect size="sm" value={params.vs === null ? "" : String(params.vs)} onChange={(e) => setScanParams({ vs: e.target.value === "" ? null : Number(e.target.value) })} aria-label={t(scanKeys.vs, "Compared with")}>
            <NativeSelectOption value="">{t(scanKeys.vs.none, "Compared with nothing")}</NativeSelectOption>
            {earlier.map((x) => (
              <NativeSelectOption key={x.id} value={String(x.id)}>
                {t(scanKeys.vs.one, "vs {at}", { at: new Date(x.started_at).toLocaleDateString() })}
                {x.setup_id === scan.setup_id ? "" : ` · ${t(scanKeys.vs.other, "another setup")}`}
              </NativeSelectOption>
            ))}
          </NativeSelect>
        )}
      </div>
      {same.length > 1 && (
        <label className="flex items-center gap-2 text-xs text-ink-soft">
          {t(scanKeys.timelapse, "Over time")}
          <Slider min={0} max={same.length - 1} step={1} value={same.findIndex((x) => x.id === scan.id)} onValueChange={(i) => setScanParams({ scan: same[i]!.id, pt: params.pt })} className="flex-1" />
          <span className="tabular-nums">{new Date(scan.started_at).toLocaleDateString()}</span>
          {target !== null && (
            <Button
              variant="ghost"
              size={button("xs")}
              disabled={recording}
              onClick={() => {
                setRecording(true);
                timelapse(same, target, term).then(
                  (blob) => {
                    const a = document.createElement("a");
                    a.href = URL.createObjectURL(blob);
                    a.download = `${gmb.name} · ${s.terms[term]}.webm`;
                    a.click();
                    URL.revokeObjectURL(a.href);
                    setRecording(false);
                  },
                  (e: unknown) => (setRecording(false), notifyFailure(e, t)),
                );
              }}
            >
              {recording ? t(scanKeys.timelapse.recording, "Recording…") : t(scanKeys.timelapse.export, "Export as video")}
            </Button>
          )}
        </label>
      )}
      {incomparable !== null && then !== null && (
        <p className="flex flex-wrap items-center gap-2 rounded-md bg-hover px-3 py-2 text-xs text-ink">
          {t(scanKeys.vs.metrics, "Figures alone: {why}.", { why: incomparable })}
          <Button
            variant="outline"
            size={button("xs")}
            onClick={() =>
              startScan(gmb.id, { ...then.data.read.setup, target: s.target }, then.data.scan.via).then(
                (n) => setScanParams({ scan: n.id, vs: then.data.scan.id }),
                (e: unknown) => notifyFailure(e, t),
              )
            }
          >
            {t(scanKeys.vs.rerun, "Re-run with that setup")}
          </Button>
        </p>
      )}
      {params.rival !== null && (
        <p className="flex items-center gap-2 rounded-md bg-accent-info/15 px-3 py-2 text-xs text-ink">
          {t(scanKeys.rival.shown, "The map reads {name}'s ranks", { name: label(params.rival) })}
          <Button variant="outline" size={button("xs")} onClick={() => setScanParams({ rival: null })}>
            {t(scanKeys.rival.back, "Back to yours")}
          </Button>
        </p>
      )}
      {fig !== null && (answers === null ? <Tiles fig={fig} was={was} depth={s.depth} /> : <AnswerTiles fig={fig} cited={loaded.code.cited_in(target!, terms) ?? null} />)}
      {params.pt !== null && <AtPoint loaded={loaded} pt={params.pt} term={term} byId={byId} target={target} label={label} />}
      {fig !== null && answers === null && fig.answered > 0 && fig.found === 0 && <Nowhere gmb={gmb} terms={s.terms} />}
      {target !== null && answers === null && <Quadrants quads={loaded.code.quadrants(target, terms, under) as Quadrant[]} />}
      {target !== null && answers === null && <Actions id={scan.id} gmb={gmb} />}
      {answers !== null && <Sources cited={loaded.code.sources(terms)} answered={fig?.answered ?? 0} />}
      <Rivals rivals={rivals} was={then === null || incomparable !== null ? null : (id) => then.code.figures(id, terms, null) as Figures} byId={byId} label={label} sort={sort} setSort={setSort} shown={params.rival} total={rivals.length} best={rivals[0]?.[1].solv ?? null} ours={fig?.solv ?? null} />
      <p className="text-xs text-ink-soft">
        {answers !== null
          ? t(scanKeys.source.answersRead, "{engine}'s answer to each term as a searcher's prompt, {where}. The order is among the businesses it is read for and those the engine names itself; its text is held, not shown.", {
              engine: ENGINE_NAME[answers.engine.kind],
              where: "country" in answers.engine ? t(scanKeys.source.country, "asked of {country}", { country: answers.engine.country }) : t(scanKeys.source.point, "asked from each point"),
            })
          : s.source.kind === "maps_pack"
          ? t(scanKeys.source.mapsRead, "The Maps pack at zoom {zoom} on a {device}, as Maps shows it from each point; ads left out.", { zoom: s.source.zoom, device: s.source.device })
          : t(scanKeys.source.listingRead, "{via}'s listing from each point: it follows the Maps pack, and is not it.", { via: loaded.data.scan.via === null ? "" : VIA_NAME[loaded.data.scan.via] })}
        {twin !== null && target !== null && <Agreement code={loaded.code} twin={twin.id} target={target} term={s.terms[term]!} kind={s.source.kind} />}
      </p>
    </div>
  );
}

/** Scan §id§'s read, handed up once loaded. */
function Lift({ id, set }: { id: number; set: (l: Loaded | null) => void }) {
  const { loaded } = useLoaded(id);
  useEffect(() => set(loaded), [loaded, set]);
  return null;
}

/** Whether two setups ask the same points to the same depth, whatever their sources. */
function sameGrid(a: RankScan["setup"], b: RankScan["setup"]): boolean {
  return JSON.stringify([a.shape, a.spacing_m, a.center, a.depth]) === JSON.stringify([b.shape, b.spacing_m, b.center, b.depth]);
}

/** How far the other source's latest scan of this grid (`twin`) agrees on `term`. */
function Agreement({ code, twin, target, term, kind }: { code: ScanRead; twin: number; target: string; term: string; kind: string }) {
  const t = useT();
  const { loaded } = useLoaded(twin);
  if (loaded === null) return null;
  const a = code.agreement(loaded.code, target).find((x) => x.term === term);
  if (a === undefined) return ` ${t(scanKeys.agreement.none, "The other source's scan of this grid did not ask ‘{term}’.", { term })}`;
  const pair = kind === "listing" ? "Listing vs Maps" : "Maps vs Listing";
  return a.rho === null
    ? ` ${t(scanKeys.agreement.few, "{pair}: too few points vary to measure ({n}).", { pair, n: a.points })}`
    : ` ${t(scanKeys.agreement, "{pair}: ρ {rho} over {n} pts.", { pair, rho: a.rho.toFixed(2), n: a.points })}`;
}

/** Past a quadrant's outer corner, clear of its points. */
function middle(points: readonly LatLng[], shape: RankScan["setup"]["shape"], corner: Quadrant["corner"]): LatLng {
  const c = shape.kind === "square" ? points[(points.length - 1) / 2]! : points[0]!;
  const lats = points.map((p) => p.lat);
  const lngs = points.map((p) => p.lng);
  const north = corner === "NorthWest" || corner === "NorthEast";
  const east = corner === "NorthEast" || corner === "SouthEast";
  const [lat, lng] = [north ? Math.max(...lats) : Math.min(...lats), east ? Math.max(...lngs) : Math.min(...lngs)];
  return { lat: lat + (lat - c.lat) * 0.25, lng: lng + (lng - c.lng) * 0.25 };
}

const VERDICT = {
  Held: (t) => t(scanKeys.verdict.held, "held"),
  CheapestGain: (t) => t(scanKeys.verdict.cheapest, "cheapest gain"),
  Contested: (t) => t(scanKeys.verdict.contested, "contested"),
  Weak: (t) => t(scanKeys.verdict.weak, "weak"),
  WithinReach: (t) => t(scanKeys.verdict.reach, "within reach"),
} satisfies Record<NonNullable<Quadrant["verdict"]>, (t: ReturnType<typeof useT>) => string>;

function chip(q: Quadrant, t: ReturnType<typeof useT>): string {
  if (q.verdict === null || q.figures.atrp === null) return "";
  return `ATRP ${q.figures.atrp.toFixed(1)} · ${VERDICT[q.verdict](t)}`;
}

function State({ scan, button, rerun, pin }: { scan: RankScan; button: ReturnType<typeof useButtonSize>; rerun: () => void; pin: Pin }) {
  const t = useT();
  const pins = usePins();
  const running = scan.state === "queued" || scan.state === "running";
  const short = scan.state === "partial" || scan.state === "cancelled" || scan.state === "failed";
  return (
    <div className="flex flex-wrap items-center gap-2 text-sm">
      <span className={cn("rounded px-2 py-0.5 text-xs", running ? "bg-accent-info/20" : short ? "bg-accent-warn/20" : "bg-positive/20")}>{SCAN_STATE[scan.state](t)}</span>
      <span className="tabular-nums text-ink-soft">{t(scanKeys.progress, "{n} of {of} answered · {spent}", { n: scan.cells, of: scan.of, spent: usd(scan.spent) })}</span>
      {scan.why !== null && <span className="text-xs text-ink-soft">{scan.why}</span>}
      {running && (
        <Button variant="outline" size={button("xs")} onClick={() => void stopScan(scan.id).catch((e: unknown) => notifyFailure(e, t))}>
          {t(scanKeys.stop, "Stop")}
        </Button>
      )}
      {short && (
        <Button variant="outline" size={button("xs")} onClick={() => void resumeScan(scan.id).catch((e: unknown) => notifyFailure(e, t))}>
          {t(scanKeys.resume, "Resume: ask what it lacks")}
        </Button>
      )}
      {!running && (
        <Button variant="outline" size={button("xs")} onClick={rerun} title={t(scanKeys.rerun.what, "The same setup asked again, compared with this one; the launcher's quote holds for it")}>
          {t(scanKeys.rerun, "Re-run")}
        </Button>
      )}
      <Button variant="ghost" size={button("xs")} onClick={() => togglePin(pin)}>
        {isPinned(pins, pin) ? t(scanKeys.pin.off, "Unpin from the hotbar") : t(scanKeys.pin.on, "Pin to the hotbar")}
      </Button>
    </div>
  );
}

const one = (v: number | null | undefined) => (v === null || v === undefined ? "–" : v.toFixed(1));

/** A change of a rank-like figure, lower better; of SoLV, higher better. */
function Delta({ now, was, higherBetter }: { now: number | null; was: number | null; higherBetter: boolean }) {
  if (now === null || was === null) return null;
  const d = higherBetter ? Math.round(now - was) : now - was;
  if (Math.abs(d) < 0.05) return <span className="text-xs text-ink-soft">±0</span>;
  const better = higherBetter ? d > 0 : d < 0;
  return <span className={cn("text-xs tabular-nums", better ? "text-positive" : "text-accent-error")}>{`${d > 0 ? "+" : "−"}${higherBetter ? Math.abs(d) : Math.abs(d).toFixed(1)}`}</span>;
}

/** An answers scan's figures: where it is named, its mean place when named, how often among the first three, and where its site is cited. */
function AnswerTiles({ fig, cited }: { fig: Figures; cited: number | null }) {
  const t = useT();
  const tile = "flex flex-col gap-0.5 rounded-lg border border-border px-3 py-2";
  const value = "text-xl tabular-nums text-ink";
  return (
    <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
      <div className={tile}>
        <span className="text-xs text-ink-soft">{t(scanKeys.answers.named, "Named in")}</span>
        <span className={value}>{`${fig.found}/${fig.answered}`}</span>
      </div>
      <div className={tile} title={t(scanKeys.answers.order.what, "Its mean place among those an answer names, over the answers naming it")}>
        <span className="text-xs text-ink-soft">{t(scanKeys.answers.order, "Mean order")}</span>
        <span className={value}>{one(fig.arp)}</span>
      </div>
      <div className={tile}>
        <span className="text-xs text-ink-soft">{t(scanKeys.answers.first, "Among the first three")}</span>
        <span className={value}>{fig.solv === null ? "–" : `${Math.round(fig.solv)}%`}</span>
      </div>
      <div className={tile} title={t(scanKeys.answers.cited.what, "Answers citing a page of its site, or its Maps listing")}>
        <span className="text-xs text-ink-soft">{t(scanKeys.answers.cited, "Cited in")}</span>
        <span className={value}>{cited === null ? "–" : `${cited}/${fig.answered}`}</span>
      </div>
    </div>
  );
}

/** The hosts the answers cite, most first. */
function Sources({ cited, answered }: { cited: readonly Cited[]; answered: number }) {
  const t = useT();
  return (
    <section className="flex flex-col gap-1">
      <h4 className="text-xs font-medium text-ink-soft">{t(scanKeys.answers.sources, "Sources the answers cite")}</h4>
      {cited.length === 0 ? (
        <p className="text-xs text-ink-soft">{t(scanKeys.answers.sources.none, "None cited.")}</p>
      ) : (
        <ul className="flex flex-col text-xs">
          {cited.slice(0, 15).map((c) => (
            <li key={c.host} className="flex gap-2 border-b border-border py-0.5 last:border-0">
              <span className="min-w-0 flex-1 truncate text-ink">{c.host}</span>
              <span className="tabular-nums text-ink-soft">{`${c.cells}/${answered}`}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** ATRP first: ARP alone hides the misses, so it never stands without where it was found. */
export function Tiles({ fig, was, depth }: { fig: Figures; was: Figures | null; depth: number }) {
  const t = useT();
  const tile = "flex flex-col gap-0.5 rounded-lg border border-border px-3 py-2";
  return (
    <div className="grid grid-cols-3 gap-2">
      <div className={tile} title={t(scanKeys.atrp.what, "Average rank over every point answered, a miss counted as {past}", { past: depth + 1 })}>
        <span className="text-xs text-ink-soft">ATRP</span>
        <span className="flex items-baseline gap-1 text-xl tabular-nums text-ink">
          {fig.answered === 0 ? "–" : fig.found === 0 ? `${depth}+` : one(fig.atrp)}
          <Delta now={fig.atrp} was={was?.atrp ?? null} higherBetter={false} />
        </span>
      </div>
      <div className={tile} title={t(scanKeys.arp.what, "Average rank over the points it is found at, to {depth}", { depth })}>
        <span className="text-xs text-ink-soft">ARP</span>
        <span className="flex items-baseline gap-1 text-xl tabular-nums text-ink">
          {one(fig.arp)}
          <Delta now={fig.arp} was={was?.arp ?? null} higherBetter={false} />
        </span>
        <span className="text-xs tabular-nums text-ink-soft">{t(scanKeys.found, "found in {n}/{of}", { n: fig.found, of: fig.answered })}</span>
      </div>
      <div className={tile} title={t(scanKeys.solv.what, "Share of the points answered where it is in the top 3")}>
        <span className="text-xs text-ink-soft">SoLV</span>
        <span className="flex items-baseline gap-1 text-xl tabular-nums text-ink">
          {fig.solv === null ? "–" : `${Math.round(fig.solv)}%`}
          <Delta now={fig.solv} was={was?.solv ?? null} higherBetter />
        </span>
      </div>
    </div>
  );
}

/** The ordering at a point: ours highlighted, each place's rating, reviews, distance from the point and category. */
function AtPoint({ loaded, pt, term, byId, target, label }: { loaded: Loaded; pt: number; term: number; byId: Map<string, Place>; target: string | null; label: (id: string) => string }) {
  const t = useT();
  const locale = useLocale();
  const answer = loaded.data.read.cells[term]?.[pt] ?? null;
  const refused = loaded.data.refused.find((r) => r.term === term && r.point === pt);
  const at = loaded.points[pt]!;
  const ids = answer?.ids ?? [];
  const ours = target === null ? -1 : ids.indexOf(target);
  const first = ids[0] === undefined ? undefined : byId.get(ids[0]);
  const card = (p: Place | undefined) => (p === undefined ? "" : `${formatDistance(metresBetween(at, { lat: p.at[0]!, lng: p.at[1]! }), locale)}${p.rating === null ? "" : `, ${p.rating.toFixed(1)}★ ${p.reviews}`}`);
  return (
    <section className="flex flex-col gap-1 rounded-lg border border-border p-3" aria-label={t(scanKeys.point, "At point {n}", { n: pt + 1 })}>
      <h4 className="text-xs text-ink-soft">{t(scanKeys.point.walk, "Point {n} · the arrow keys walk the points, Escape leaves them", { n: pt + 1 })}</h4>
      {refused !== undefined ? (
        <p className="text-sm text-ink">{t(scanKeys.point.refused, "Google refused it: {why}", { why: refused.why })}</p>
      ) : answer === null ? (
        <p className="text-sm text-ink-soft">{t(scanKeys.point.lacking, "Not answered yet.")}</p>
      ) : (
        <>
          <p className="text-sm text-ink">
            {ours >= 0 ? t(scanKeys.point.ours, "You're #{n} here", { n: ours + 1 }) : t(scanKeys.point.past, "You're not in its first {depth}", { depth: loaded.data.read.setup.depth })}
            {ours !== 0 && first !== undefined && ` · ${t(scanKeys.point.first, "#1 is {name} ({card})", { name: first.name, card: card(first) })}`}
          </p>
          <ol className="flex flex-col text-xs">
            {ids.slice(0, 20).map((id, i) => {
              const p = byId.get(id);
              return (
                <li key={id} className={cn("flex gap-2 px-1 py-0.5", id === target && "rounded bg-selected font-semibold")}>
                  <span className="w-5 text-right tabular-nums text-ink-soft">{i + 1}</span>
                  <span className="min-w-0 flex-1 truncate" title={p === undefined ? t(scanKeys.unknown, "Its details are not held") : undefined}>
                    {label(id)}
                  </span>
                  <span className="text-ink-soft">{card(p)}</span>
                  <span className="max-w-32 truncate text-ink-soft">{p === undefined ? "" : (kindLabel(p) ?? "")}</span>
                </li>
              );
            })}
          </ol>
        </>
      )}
    </section>
  );
}

/** Found nowhere: what of the GBP's we can check, Google asked only when the person presses, at its price. */
function Nowhere({ gmb, terms }: { gmb: Gmb; terms: readonly string[] }) {
  const t = useT();
  const button = useButtonSize();
  const held = useTokens();
  const spend = useSpendConfirm();
  const { reload } = useGmails();
  const [checking, setChecking] = useState(false);
  const prices = held.status === "ok" ? held.data.prices : null;
  const [profile, photo] = [prices?.["places.profile"], prices?.["places.photo"]];
  // a Sync: its profile, and up to 10 photos Google counts only once asked
  const price = profile === undefined || photo === undefined ? undefined : profile + 10 * photo;
  const check = () =>
    void spend.ask(price, async () => {
      setChecking(true);
      try {
        const synced = await syncGmb(gmb);
        toast(t(scanKeys.nowhere.synced, "{name} is on Maps under this place id: Sync read it again", { name: synced.name }));
      } catch (e) {
        notifyFailure(e, t);
      } finally {
        setChecking(false);
      }
      reload();
    });
  const named = terms.some((x) => gmb.name.toLowerCase().includes(x.toLowerCase()));
  return (
    <section className="flex flex-col gap-1 rounded-lg border border-accent-warn/50 bg-accent-warn/10 p-3 text-sm text-ink">
      <p className="font-medium">{t(scanKeys.nowhere, "Found at no point, for any term.")}</p>
      <ul className="list-disc pl-5 text-xs">
        {gmb.state === "suspended" && <li>{t(scanKeys.nowhere.suspended, "It is suspended: Google shows it nowhere until it is reinstated.")}</li>}
        {!named && <li>{t(scanKeys.nowhere.name, "None of the terms is in its name, which is what Google matches first.")}</li>}
        {gmb.google_primary === null && <li>{t(scanKeys.nowhere.category, "Its primary category on Google is not known: a Sync reads it.")}</li>}
        <li>{t(scanKeys.nowhere.place, "Check it is still open on Maps under this place id.")}</li>
      </ul>
      {spend.dialog}
      {gmb.state === "verified" && (
        <Button variant="outline" size={button("xs")} className="self-start" disabled={checking || price === undefined} onClick={check}>
          {t(scanKeys.nowhere.check, "Check it is still on Maps · at most {n}", { n: price === undefined ? "…" : usd(price) })}
        </Button>
      )}
    </section>
  );
}

const CORNER = {
  NorthWest: (t) => t(scanKeys.corner.nw, "North-west"),
  NorthEast: (t) => t(scanKeys.corner.ne, "North-east"),
  SouthWest: (t) => t(scanKeys.corner.sw, "South-west"),
  SouthEast: (t) => t(scanKeys.corner.se, "South-east"),
} satisfies Record<Quadrant["corner"], (t: ReturnType<typeof useT>) => string>;

function Quadrants({ quads }: { quads: readonly Quadrant[] }) {
  const t = useT();
  return (
    <section className="flex flex-col gap-1">
      <h4 className="text-xs font-medium text-ink-soft" title={t(scanKeys.quadrants.what, "Held at an ATRP of 3 or better; weak past 10, the cheapest gain where rivals press little (a study's pressure, under its 50th percentile)")}>
        {t(scanKeys.quadrants, "Quadrants")}
      </h4>
      <table className="text-xs">
        <tbody>
          {quads.map((q) => (
            <tr key={q.corner} className="border-b border-border last:border-0">
              <td className="py-1 text-ink">{CORNER[q.corner](t)}</td>
              <td className="tabular-nums">ATRP {one(q.figures.atrp)}</td>
              <td className="tabular-nums">{t(scanKeys.found, "found in {n}/{of}", { n: q.figures.found, of: q.figures.answered })}</td>
              <td className="tabular-nums">{q.pressure === null ? t(scanKeys.quadrants.noStudy, "no study") : t(scanKeys.quadrants.pressure, "pressure {p}", { p: Math.round(q.pressure) })}</td>
              <td className="text-ink">{q.verdict === null ? "–" : VERDICT[q.verdict](t)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

function Rivals({
  rivals,
  was,
  byId,
  label,
  sort,
  setSort,
  shown,
  total,
  best,
  ours,
}: {
  rivals: readonly [string, Figures][];
  was: ((id: string) => Figures) | null;
  byId: Map<string, Place>;
  label: (id: string) => string;
  sort: "solv" | "atrp" | "found";
  setSort: (s: "solv" | "atrp" | "found") => void;
  shown: string | null;
  total: number;
  best: number | null;
  ours: number | null;
}) {
  const t = useT();
  const active = rivals.filter(([, f]) => (f.solv ?? 0) > 0).length;
  const head = (k: "solv" | "atrp" | "found", label: string) => (
    <th className="py-1 text-left font-medium">
      <button type="button" className={cn("hover:underline", sort === k && "text-ink")} onClick={() => setSort(k)}>
        {label}
      </button>
    </th>
  );
  return (
    <section className="flex flex-col gap-1">
      <h4 className="flex items-baseline gap-2 text-xs font-medium text-ink-soft">
        {t(scanKeys.rivals, "Rivals")}
        <span className="font-normal">{t(scanKeys.rivals.count, "{active} in a top 3 of {total} seen", { active, total })}</span>
        {best !== null && ours !== null && best > ours && <span className="font-normal">{t(scanKeys.rivals.gap, "the best's SoLV {gap} points over yours", { gap: Math.round(best - ours) })}</span>}
      </h4>
      <table className="text-xs text-ink-soft">
        <thead>
          <tr>
            <th className="py-1 text-left font-medium">{t(scanKeys.rivals.name, "Place")}</th>
            {head("solv", "SoLV")}
            {head("atrp", "ATRP")}
            {head("found", t(scanKeys.rivals.found, "Found"))}
          </tr>
        </thead>
        <tbody>
          {rivals.slice(0, 25).map(([id, f]) => {
            const p = byId.get(id);
            return (
              <tr key={id} className={cn("cursor-pointer border-b border-border last:border-0 hover:bg-hover", shown === id && "bg-accent-info/15")} onClick={() => setScanParams({ rival: shown === id ? null : id })}>
                <td className="max-w-48 truncate py-1 text-ink">
                  {label(id)}
                  {p?.rating !== null && p?.rating !== undefined && <span className="text-ink-soft">{` · ${p.rating.toFixed(1)}★ ${p.reviews}`}</span>}
                </td>
                <td className="tabular-nums">
                  {f.solv === null ? "–" : `${Math.round(f.solv)}%`} {was !== null && <Delta now={f.solv} was={was(id).solv} higherBetter />}
                </td>
                <td className="tabular-nums">{one(f.atrp)}</td>
                <td className="tabular-nums">{`${f.found}/${f.answered}`}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </section>
  );
}
