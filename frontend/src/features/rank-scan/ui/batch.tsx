"use client";

import { Button, Checkbox, Input, Item, ItemActions, ItemContent, ItemGroup, ItemTitle, Skeleton, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { useEffect, useMemo, useState } from "react";

import { LANG, categoryName, openWindow, saveArea, useCategories, useGmails } from "@/entities/gmb";
import { usd } from "@/entities/tokens";
import { api, ok, sites } from "@/shared/api";
import type { Gmb, LatLng, RankScan, RankScanBatch, RankScanCut, Setup } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { useAt } from "@/shared/lib/location";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

import { M_PER_MI, VIA_NAME, type Via, drawScan, metresBetween, milesIn, pointsOf, quoteScan, readOf, SCAN_STATE, scanKeys, startBatch, useBatch, useBatches, useScanRead, useScanSources } from "../model/scan";

type Source = { kind: "listing" } | { kind: "maps_pack"; zoom: number | null; device: "mobile" | "desktop" | null };

const SIDES = [3, 5, 7, 9] as const;
const DEPTHS = [20, 40, 60, 80, 100] as const;

/** Who answers a listing's scans, of those this conductor configured: none picked unless one is. */
function ViaPick({ vias, via, set }: { vias: readonly Via[]; via: Via | null; set: (v: Via) => void }) {
  const t = useT();
  return (
    <ToggleGroup type="single" variant="outline" size="sm" value={via ?? ""} onValueChange={(v) => (v === "places" || v === "data_for_seo") && set(v)} aria-label={t(scanKeys.source.via, "Answered by")}>
      {vias.map((v) => (
        <ToggleGroupItem key={v} value={v}>
          {VIA_NAME[v]}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}
const DAY = 24 * 3600 * 1000;

/** `at` (the window's): `b<id>` a batch read; a launcher of `pins:<gmb>,…`, `area` or `cat:<gcid>.<country>`; empty, the batches. */
/** The study shown on the map (`shown`, by identity), and its demand under points. */
export type Demand = { shown: unknown; demandAt: (points: readonly LatLng[]) => Promise<number[] | null> };

/** `study`: the map panel opened on the area (a slug) saved from a scan's grid. */
export function ScansWindow({ at, demand, study }: { at: string; demand: Demand | null; study: (area: string) => void }) {
  if (at.startsWith("b")) return <BatchRead id={Number(at.slice(1))} study={study} />;
  if (at === "area") return <AreaLauncher />;
  if (at.startsWith("pins:")) return <BatchLauncher kind="pins" ids={at.slice(5).split(",").map(Number)} category={null} demand={demand} />;
  if (at.startsWith("cat:")) {
    const [trade, country] = at.slice(4).split(".") as [string, string];
    return <BatchLauncher kind="category" ids={null} category={{ trade, country }} demand={demand} />;
  }
  if (at === "") return <Batches />;
  throw new Error(`?scans=${at}: not a batch, nor a launcher`);
}

function Batches() {
  const t = useT();
  const locale = useLocale();
  const read = useBatches();
  if (read.status === "loading") return <Skeleton className="m-5 h-24" />;
  if (read.status === "error") return <ErrorState failure={read.failure} onRetry={read.reload} />;
  return (
    <ItemGroup className="divide-y divide-border p-5">
      {read.data.batches.map((b) => (
        <Item key={b.id} asChild size="sm" className="text-left hover:bg-hover">
          <button type="button" onClick={() => openWindow({ kind: "scans", at: `b${b.id}` })}>
            <ItemContent>
              <ItemTitle>{b.title}</ItemTitle>
            </ItemContent>
            <ItemActions className="text-ink-soft">{new Date(b.created_at).toLocaleDateString(locale, { dateStyle: "medium" })}</ItemActions>
          </button>
        </Item>
      ))}
      {read.data.batches.length === 0 && <p className="text-sm text-ink-soft">{t(scanKeys.batch.none, "No batch yet: the outline's selection, a category or the map's area starts one.")}</p>}
    </ItemGroup>
  );
}

/** Its 90 days' leads, as sites counts them: what it is worth to us. */
async function leads90(gmb: number, now: number): Promise<number> {
  const from = new Date(now - 90 * DAY).toISOString().slice(0, 10);
  let n = 0;
  let cursor: string | null = null;
  do {
    const page: { leads: unknown[]; next_cursor: string | null } = await ok(sites.GET("/leads", { params: { query: { gmb: String(gmb), created_from: from, limit: 200, cursor } } }));
    n += page.leads.length;
    cursor = page.next_cursor;
  } while (cursor !== null);
  return n;
}

type Row = { gmb: Gmb; why: string | null; v: number | null; d: number | null };

/** Each GBP's demand percentile under its pin, by the study shown; null where none is shown or a pin is off it. */
function useDemand(gmbs: readonly Gmb[] | null, demand: Demand | null): ReadonlyMap<number, number> | null {
  const [got, setGot] = useState<{ of: unknown; d: Map<number, number> } | null>(null);
  const pinned = (gmbs ?? []).filter((g) => g.location !== null);
  const key = JSON.stringify(pinned.map((g) => g.id));
  useEffect(() => {
    if (demand === null || pinned.length === 0) return;
    let live = true;
    void demand.demandAt(pinned.map((g) => ({ lat: g.location!.lat, lng: g.location!.lng }))).then((d) => live && setGot(d === null ? null : { of: demand.shown, d: new Map(pinned.map((g, i) => [g.id, d[i]!])) }));
    return () => {
      live = false;
    };
    // `key` is the GBPs pinned, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, demand]);
  return demand !== null && got !== null && got.of === demand.shown ? got.d : null;
}

/**
 * A batch of the person's GBPs, each on its own pin: the terms (a category's all, or typed), the grid, the depth.
 * Ordered by W = V × (1 − D): V its 90 days' leads, D its latest SoLV on the terms (never scanned: ahead of all);
 * cut, last first, to what the person holds, what is cut named. Draft and Verifying GBPs are skipped, said why.
 */
function BatchLauncher({ kind, ids, category, demand }: { kind: "pins" | "category"; ids: readonly number[] | null; category: { trade: string; country: string } | null; demand: Demand | null }) {
  const t = useT();
  const locale = useLocale();
  const size = useControlSize();
  const button = useButtonSize();
  const gmails = useGmails();
  const categories = useCategories();
  const all = gmails.status === "ok" ? gmails.data.gmbs : null;
  const gmbs = useMemo(
    () => (all === null ? null : all.filter((g) => (ids !== null ? ids.includes(g.id) : g.trade === category!.trade && g.country?.code === category!.country))),
    [all, ids, category],
  );
  const cat = category === null || categories.status !== "ok" ? null : (categories.data.find((c) => c.trade.id === category.trade && c.country === category.country) ?? null);
  const fixed = kind === "category" ? (cat?.head.keywords.map((k) => k.text) ?? null) : null;
  const [typed, setTyped] = useState("");
  const [terms, setTerms] = useState<string[]>([]);
  const [side, setSide] = useState<number | null>(null);
  const [spacing, setSpacing] = useState("");
  const [depth, setDepth] = useState<number | null>(null);
  const [source, setSource] = useState<Source | null>(null);
  const sources = useScanSources();
  const why = sources.status === "ok" ? sources.data : null;
  const [picked, setVia] = useState<Via | null>(null);
  const via = source?.kind === "listing" ? (picked ?? (why?.vias.length === 1 ? why.vias[0]! : null)) : null;
  const [rows, setRows] = useState<Row[] | null>(null);
  const demands = useDemand(gmbs, demand);
  const [price, setPrice] = useState<{ search: number; balance: number } | null>(null);
  const [starting, setStarting] = useState(false);
  const use = fixed ?? terms;
  const miles = milesIn(gmbs?.[0]?.country?.code);
  const unit = miles ? M_PER_MI : 1000;
  const spacingM = Math.round(Number(spacing) * unit);

  const setupOf = (g: Gmb): Setup | null =>
    g.place_id === null || g.location === null || g.country === null || side === null || depth === null || use.length === 0 || !(spacingM > 0) || source === null || (source.kind === "listing" && via === null) || (source.kind === "maps_pack" && (source.zoom === null || source.device === null))
      ? null
      : {
          target: { place_id: g.place_id, name: g.name, at: { lat: g.location.lat, lng: g.location.lng } },
          terms: use,
          language: LANG[g.country.code],
          shape: { kind: "square", side },
          spacing_m: spacingM,
          center: { lat: g.location.lat, lng: g.location.lng },
          off: [],
          depth,
          source: source.kind === "listing" ? { kind: "listing" } : { kind: "maps_pack", zoom: source.zoom!, device: source.device! },
        };

  const key = JSON.stringify([gmbs?.map((g) => g.id), use]);
  useEffect(() => {
    if (gmbs === null) return;
    let live = true;
    const now = Date.now();
    void Promise.all(
      gmbs.map(async (g): Promise<Row> => {
        const why = g.state === "draft" || g.state === "verifying" ? t(scanKeys.batch.notOnGoogle, "not on Google yet") : g.place_id === null || g.location === null ? t(scanKeys.batch.noPin, "no pin") : null;
        if (why !== null) return { gmb: g, why, v: null, d: null };
        const [v, scans] = await Promise.all([leads90(g.id, now).catch(() => null), ok(fetchScans(g.id))]);
        const last = scans.scans.find((s) => use.every((x) => s.setup.terms.includes(x)) && s.figures !== null && s.figures.answered > 0);
        return { gmb: g, why: null, v, d: last === undefined ? null : solvOn(last, use) };
      }),
    ).then(
      (r) => live && setRows(r),
      (e: unknown) => live && notifyFailure(e, t),
    );
    return () => {
      live = false;
    };
    // `key` is the GBPs and the terms, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  const first = gmbs?.find((g) => setupOf(g) !== null);
  const sample = first === undefined ? null : setupOf(first);
  const sampleKey = JSON.stringify([sample, via]);
  useEffect(() => {
    if (sample === null) return;
    let live = true;
    quoteScan(sample, via).then(
      (q) => live && setPrice({ search: q.search, balance: q.balance }),
      (e: unknown) => live && notifyFailure(e, t),
    );
    return () => {
      live = false;
    };
    // `sampleKey` is the setup, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sampleKey]);

  // each GBP's grid on the map at once
  const drawn = JSON.stringify(rows?.filter((r) => r.why === null).map((r) => setupOf(r.gmb)));
  useEffect(() => {
    const setups = rows?.filter((r) => r.why === null).map((r) => setupOf(r.gmb)).filter((s): s is Setup => s !== null) ?? [];
    if (setups.length === 0) return drawScan(null);
    let live = true;
    void Promise.all(setups.map(pointsOf)).then((all) => {
      if (!live) return;
      const points = all.flatMap((a) => a.points);
      drawScan({ kind: "setup", points, off: new Set(), center: setups[0]!.center, toggle: () => {}, move: () => {} });
    });
    return () => {
      live = false;
    };
    // `drawn` is the setups, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [drawn]);
  useEffect(() => () => drawScan(null), []);

  if (gmbs === null || (kind === "category" && cat === null && categories.status !== "ok")) return <Skeleton className="m-5 h-32" />;
  if (kind === "category" && cat === null) return <p className="p-5 text-sm text-ink-soft">{t(scanKeys.batch.noCategory, "This category is not set up: it has no terms to scan its GBPs on.")}</p>;

  const eligible = (rows ?? []).filter((r) => r.why === null);
  const anyV = eligible.some((r) => r.v !== null && r.v > 0);
  // a GBP the study does not cover drops the factor for the whole batch
  const withDemand = demands !== null && eligible.every((r) => demands.has(r.gmb.id));
  const w = (r: Row) => (r.d === null ? Infinity : (anyV ? (r.v ?? 0) : 1) * (1 - r.d / 100) * (withDemand ? demands.get(r.gmb.id)! / 100 : 1));
  const ordered = eligible.toSorted((a, b) => w(b) - w(a) || (b.v ?? 0) - (a.v ?? 0));
  const cost = (g: Gmb) => (price === null || setupOf(g) === null ? null : use.length * (side ?? 0) ** 2 * price.search);
  const kept: Row[] = [];
  const cut: RankScanCut[] = (rows ?? []).filter((r) => r.why !== null).map((r) => ({ gmb: r.gmb.id, name: r.gmb.name, why: r.why! }));
  let total = 0;
  for (const r of ordered) {
    const c = cost(r.gmb);
    if (c === null) {
      kept.push(r);
      continue;
    }
    if (price !== null && total + c > price.balance) cut.push({ gmb: r.gmb.id, name: r.gmb.name, why: t(scanKeys.batch.cutBalance, "past what you can spend") });
    else {
      kept.push(r);
      total += c;
    }
  }
  const title = kind === "category" && cat !== null ? categoryName(cat.trade, cat.country, locale) : t(scanKeys.batch.pins, "{n} of your pins", { n: gmbs.length });
  const start = () => {
    setStarting(true);
    startBatch({
      kind,
      title,
      trade: category?.trade ?? null,
      country: category?.country ?? null,
      via,
      scans: kept.map((r) => ({ gmb: r.gmb.id, setup: setupOf(r.gmb)! })),
      cut,
    }).then(
      (b) => openWindow({ kind: "scans", at: `b${b.id}` }, "replace"),
      (e: unknown) => (setStarting(false), notifyFailure(e, t)),
    );
  };
  return (
    <div className="flex flex-col gap-4 p-5">
      <h3 className="text-sm font-semibold text-ink">{title}</h3>
      <section className="flex flex-col gap-2">
        <h4 className="text-xs font-medium text-ink-soft">{t(scanKeys.terms, "Terms")}</h4>
        {fixed !== null ? (
          <p className="text-sm text-ink">
            {fixed.join(", ")} <span className="text-xs text-ink-soft">{t(scanKeys.batch.allTerms, "· the category's, all of them, so its GBPs compare")}</span>
          </p>
        ) : (
          <div className="flex flex-wrap items-center gap-2">
            {terms.map((x) => (
              <label key={x} className="flex items-center gap-1 rounded-md border border-primary px-2 py-1 text-sm">
                <Checkbox checked onCheckedChange={() => setTerms(terms.filter((y) => y !== x))} />
                {x}
              </label>
            ))}
            <Input size={size} value={typed} onChange={(e) => setTyped(e.target.value)} onKeyDown={(e) => e.key === "Enter" && typed.trim() !== "" && (setTerms([...new Set([...terms, typed.trim()])]), setTyped(""))} placeholder={t(scanKeys.terms.typed, "Another term")} aria-label={t(scanKeys.terms.typed, "Another term")} className="w-48" />
            <Button variant="outline" size={button("sm")} disabled={typed.trim() === ""} onClick={() => (setTerms([...new Set([...terms, typed.trim()])]), setTyped(""))}>
              {t(scanKeys.terms.add, "Add")}
            </Button>
          </div>
        )}
      </section>
      <section className="flex flex-wrap items-center gap-2 text-sm text-ink">
        <ToggleGroup
          type="single"
          variant="outline"
          size="sm"
          value={source?.kind ?? ""}
          onValueChange={(v) => (v === "listing" ? setSource({ kind: "listing" }) : v === "maps_pack" && setSource({ kind: "maps_pack", zoom: null, device: null }))}
          aria-label={t(scanKeys.source, "Where the orderings come from")}
        >
          <ToggleGroupItem value="listing" disabled={why === null || why.vias.length === 0}>
            {t(scanKeys.source.listingName, "Listing")}
          </ToggleGroupItem>
          <ToggleGroupItem value="maps_pack" disabled={why === null || why.maps_pack !== null} title={why?.maps_pack ?? undefined}>
            {t(scanKeys.source.mapsName, "Maps pack")}
          </ToggleGroupItem>
        </ToggleGroup>
        {source?.kind === "listing" && why !== null && <ViaPick vias={why.vias} via={via} set={setVia} />}
        {source?.kind === "maps_pack" && (
          <>
            <ToggleGroup type="single" variant="outline" size="sm" value={source.zoom === null ? "" : String(source.zoom)} onValueChange={(v) => v !== "" && setSource({ ...source, zoom: Number(v) })}>
              {[13, 15, 17].map((z) => (
                <ToggleGroupItem key={z} value={String(z)} className="tabular-nums">
                  {z}z
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            <ToggleGroup type="single" variant="outline" size="sm" value={source.device ?? ""} onValueChange={(v) => (v === "mobile" || v === "desktop") && setSource({ ...source, device: v })}>
              <ToggleGroupItem value="mobile">{t(scanKeys.source.mobile, "Phone")}</ToggleGroupItem>
              <ToggleGroupItem value="desktop">{t(scanKeys.source.desktop, "Desktop")}</ToggleGroupItem>
            </ToggleGroup>
          </>
        )}
      </section>
      {why?.maps_pack != null && <p className="text-xs text-ink-soft">{t(scanKeys.source.mapsUnavailable, "Maps pack unavailable: {why}", { why: why.maps_pack })}</p>}
      <section className="flex flex-wrap items-center gap-2 text-sm text-ink">
        <ToggleGroup type="single" variant="outline" size="sm" className="flex-wrap" value={side === null ? "" : String(side)} onValueChange={(v) => v !== "" && setSide(Number(v))}>
          {SIDES.map((s) => (
            <ToggleGroupItem key={s} value={String(s)} className="tabular-nums">
              {s}×{s}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <Input size={size} type="number" min={0.1} step={0.1} value={spacing} onChange={(e) => setSpacing(e.target.value)} className="w-20 tabular-nums" aria-label={t(scanKeys.spacing, "Between points")} />
        {miles ? "mi" : "km"}
        <ToggleGroup type="single" variant="outline" size="sm" value={depth === null ? "" : String(depth)} onValueChange={(v) => v !== "" && setDepth(Number(v))} aria-label={t(scanKeys.depth, "Read to")}>
          {DEPTHS.map((d) => (
            <ToggleGroupItem key={d} value={String(d)}>
              {d}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </section>
      <section className="flex flex-col gap-1">
        <h4 className="text-xs font-medium text-ink-soft" title={t(scanKeys.batch.w, "W = its 90 days' leads × (1 − its latest SoLV on these terms) × the demand under its pin; never scanned on them goes first")}>
          {t(scanKeys.batch.order, "In order of W")}
          {!anyV && rows !== null && ` · ${t(scanKeys.batch.noLeads, "no leads in 90 days for any: ordered by SoLV alone")}`}
          {withDemand ? ` · ${t(scanKeys.batch.demand, "× demand under its pin, by the study shown")}` : ` · ${t(scanKeys.batch.noDemand, "demand left out: no study shown covers every pin")}`}
        </h4>
        {rows === null ? (
          <Skeleton className="h-16" />
        ) : (
          <ItemGroup className="divide-y divide-border rounded-panel border border-border">
            {[...kept.map((r) => ({ r, out: null as string | null })), ...cut.map((c) => ({ r: (rows.find((x) => x.gmb.id === c.gmb) ?? null)!, out: c.why }))].map(({ r, out }) => (
              <Item key={r.gmb.id} size="sm" role="listitem" className={cn("flex-nowrap", out !== null && "text-ink-soft")}>
                <ItemContent className="min-w-0">
                  <ItemTitle className={cn("w-full truncate", out !== null && "line-through decoration-ink-soft/50")}>{r.gmb.name}</ItemTitle>
                </ItemContent>
                <ItemActions className="text-xs tabular-nums">
                  <span>{r.v === null ? "–" : t(scanKeys.batch.leads, "{n} leads", { n: r.v })}</span>
                  <span>{r.d === null ? t(scanKeys.batch.unscanned, "never scanned") : `SoLV ${Math.round(r.d)}%`}</span>
                  {out !== null && <span>{out}</span>}
                </ItemActions>
              </Item>
            ))}
          </ItemGroup>
        )}
      </section>
      <Button size={button("md")} disabled={starting || kept.length === 0 || price === null || kept.some((r) => setupOf(r.gmb) === null)} onClick={start}>
        {t(scanKeys.batch.start, "Scan {n} GBPs · {searches} orderings · up to {cost}", { n: kept.length, searches: kept.length * use.length * (side ?? 0) ** 2, cost: usd(total) })}
      </Button>
      {price !== null && <p className="text-xs text-ink-soft">{t(scanKeys.batch.balance, "You can spend {n}; each rival no listing described costs its description once.", { n: usd(price.balance) })}</p>}
    </div>
  );
}

const fetchScans = (gmb: number) => api.GET("/gmbs/{id}/scans", { params: { path: { id: gmb } } });

/** Its mean SoLV over `terms` in `s`. */
function solvOn(s: RankScan, terms: readonly string[]): number | null {
  const v = terms.map((x) => s.by_term[s.setup.terms.indexOf(x)]?.solv ?? null);
  return v.some((x) => x === null) ? null : v.reduce<number>((a, b) => a + b!, 0) / v.length;
}

/** One grid over the map's middle with no GBP of the person's: rivals ranked alone, a market read before opening there. */
function AreaLauncher() {
  const t = useT();
  const size = useControlSize();
  const button = useButtonSize();
  const at = useAt();
  const mid = at.view === "home" ? (at.params.at ?? null) : null;
  const center: LatLng | null = mid === null ? null : { lat: mid[0], lng: mid[1] };
  const [term, setTerm] = useState("");
  const [side, setSide] = useState<number | null>(null);
  const [spacing, setSpacing] = useState("");
  const [depth, setDepth] = useState<number | null>(null);
  const [language, setLanguage] = useState<string | null>(null);
  const sources = useScanSources();
  const vias = sources.status === "ok" ? sources.data.vias : null;
  const [picked, setVia] = useState<Via | null>(null);
  const via = picked ?? (vias?.length === 1 ? vias[0]! : null);
  const [starting, setStarting] = useState(false);
  const spacingM = Math.round(Number(spacing) * 1000);
  const setup: Setup | null =
    center === null || side === null || depth === null || language === null || term.trim() === "" || !(spacingM > 0)
      ? null
      : { target: null, terms: [term.trim()], language, shape: { kind: "square", side }, spacing_m: spacingM, center, off: [], depth, source: { kind: "listing" } };
  const key = JSON.stringify(setup);
  useEffect(() => {
    if (setup === null) return drawScan(null);
    let live = true;
    void pointsOf(setup).then(({ points }) => live && drawScan({ kind: "setup", points, off: new Set(), center: setup.center, toggle: () => {}, move: () => {} }));
    return () => {
      live = false;
    };
    // `key` is the setup, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  useEffect(() => () => drawScan(null), []);
  if (center === null) return <p className="p-5 text-sm text-ink-soft">{t(scanKeys.area.noMap, "Open it over the map: its middle is the grid's.")}</p>;
  return (
    <div className="flex flex-col gap-3 p-5 text-sm">
      <p className="text-xs text-ink-soft">{t(scanKeys.area.what, "A grid over the map's middle, following no GBP of yours: who ranks there, before you open there.")}</p>
      <Input size={size} value={term} onChange={(e) => setTerm(e.target.value)} placeholder={t(scanKeys.area.term, "The term, as a customer types it")} />
      <ToggleGroup type="single" variant="outline" size="sm" value={language ?? ""} onValueChange={(v) => typeof v === "string" && v !== "" && setLanguage(v)} aria-label={t(scanKeys.area.language, "The language it is typed in")}>
        {[...new Set(Object.values(LANG))].map((l) => (
          <ToggleGroupItem key={l} value={l}>
            {l}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      {vias !== null && <ViaPick vias={vias} via={via} set={setVia} />}
      <div className="flex flex-wrap items-center gap-2">
        <ToggleGroup type="single" variant="outline" size="sm" className="flex-wrap" value={side === null ? "" : String(side)} onValueChange={(v) => v !== "" && setSide(Number(v))}>
          {SIDES.map((s) => (
            <ToggleGroupItem key={s} value={String(s)} className="tabular-nums">
              {s}×{s}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <Input size={size} type="number" min={0.1} step={0.1} value={spacing} onChange={(e) => setSpacing(e.target.value)} className="w-20 tabular-nums" aria-label={t(scanKeys.spacing, "Between points")} />
        km
        <ToggleGroup type="single" variant="outline" size="sm" value={depth === null ? "" : String(depth)} onValueChange={(v) => v !== "" && setDepth(Number(v))} aria-label={t(scanKeys.depth, "Read to")}>
          {DEPTHS.map((d) => (
            <ToggleGroupItem key={d} value={String(d)}>
              {d}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </div>
      <Button
        size={button("md")}
        disabled={setup === null || via === null || starting}
        onClick={() => {
          setStarting(true);
          startBatch({ kind: "area", title: t(scanKeys.area.title, "‘{term}’ around {at}", { term: term.trim(), at: `${center.lat.toFixed(3)}, ${center.lng.toFixed(3)}` }), trade: null, country: null, via, scans: [{ gmb: null, setup: setup! }], cut: [] }).then(
            (b) => openWindow({ kind: "scans", at: `b${b.id}` }, "replace"),
            (e: unknown) => (setStarting(false), notifyFailure(e, t)),
          );
        }}
      >
        {t(scanKeys.area.start, "Scan this area")}
      </Button>
    </div>
  );
}

/**
 * A batch read (09f2): each GBP's figures, and the medians over the terms all its GBPs' scans share; an area's,
 * the rivals that rank there, with what to do next.
 */
function BatchRead({ id, study }: { id: number; study: (area: string) => void }) {
  const t = useT();
  const read = useBatch(id);
  if (read.status === "loading") return <Skeleton className="m-5 h-32" />;
  if (read.status === "error") return <ErrorState failure={read.failure} onRetry={read.reload} />;
  const b: RankScanBatch = read.data;
  const shared = b.scans.length === 0 ? [] : b.scans[0]!.setup.terms.filter((x) => b.scans.every((s) => s.setup.terms.includes(x)));
  const median = (v: number[]) => (v.length === 0 ? null : v.toSorted((a, c) => a - c)[Math.floor((v.length - 1) / 2)]!);
  const of = (pick: (f: NonNullable<RankScan["figures"]>) => number | null) =>
    median(b.scans.flatMap((s) => shared.map((x) => s.by_term[s.setup.terms.indexOf(x)]).flatMap((f) => (f === undefined || f.answered === 0 ? [] : [pick(f)].filter((v): v is number => v !== null)))));
  const running = b.scans.filter((s) => s.state === "queued" || s.state === "running").length;
  return (
    <div className="flex flex-col gap-4 p-5 text-sm">
      <h3 className="font-semibold text-ink">{b.title}</h3>
      {running > 0 && <p className="text-xs text-ink-soft">{t(scanKeys.batch.running, "{n} still scanning", { n: running })}</p>}
      {b.kind !== "area" && (
        <>
          <div className="grid grid-cols-3 gap-2">
            {[
              ["ATRP", of((f) => f.atrp), (v: number) => v.toFixed(1)],
              ["ARP", of((f) => f.arp), (v: number) => v.toFixed(1)],
              ["SoLV", of((f) => f.solv), (v: number) => `${Math.round(v)}%`],
            ].map(([name, v, fmt]) => (
              <div key={name as string} className="rounded-lg border border-border px-3 py-2">
                <p className="text-xs text-ink-soft">{t(scanKeys.batch.median, "median {name}", { name: name as string })}</p>
                <p className="text-xl tabular-nums text-ink">{v === null ? "–" : (fmt as (v: number) => string)(v as number)}</p>
              </div>
            ))}
          </div>
          <p className="text-xs text-ink-soft">{t(scanKeys.batch.shared, "Over the terms every GBP was scanned on: {terms}", { terms: shared.join(", ") || "–" })}</p>
          <ItemGroup className="divide-y divide-border rounded-panel border border-border">
            {b.scans.map((s) => (
              <Item key={s.id} asChild size="sm" className="flex-nowrap text-left hover:bg-hover">
                <button type="button" onClick={() => openWindow({ kind: "gbp", gmb: s.gmb_id!, tab: "ranking" })}>
                  <ItemContent className="min-w-0">
                    <ItemTitle className="w-full truncate">{s.setup.target?.name}</ItemTitle>
                  </ItemContent>
                  <ItemActions className="text-xs tabular-nums">{s.figures === null || s.figures.answered === 0 ? SCAN_STATE[s.state](t) : `ATRP ${s.figures.atrp?.toFixed(1) ?? "–"} · SoLV ${Math.round(s.figures.solv ?? 0)}%`}</ItemActions>
                </button>
              </Item>
            ))}
            {b.cut.map((c) => (
              <Item key={c.gmb} size="sm" role="listitem" className="flex-nowrap text-ink-soft">
                <ItemContent className="min-w-0">
                  <ItemTitle className="w-full truncate">{c.name}</ItemTitle>
                </ItemContent>
                <ItemActions className="text-xs">{c.why}</ItemActions>
              </Item>
            ))}
          </ItemGroup>
          <Later batch={b} />
        </>
      )}
      {b.kind === "area" && b.scans[0] !== undefined && <AreaRead scan={b.scans[0]} study={study} />}
    </div>
  );
}

/** A category's terms added since the batch: not yet scanned, with a catch-up of those alone. */
function Later({ batch }: { batch: RankScanBatch }) {
  const t = useT();
  const locale = useLocale();
  const categories = useCategories();
  if (batch.kind !== "category" || categories.status !== "ok") return null;
  const cat = categories.data.find((c) => c.trade.id === batch.trade && c.country === batch.country);
  if (cat === undefined || batch.scans.length === 0) return null;
  const asked = new Set(batch.scans.flatMap((s) => s.setup.terms));
  const added = cat.head.keywords.map((k) => k.text).filter((x) => !asked.has(x));
  if (added.length === 0) return null;
  return (
    <div className="flex flex-col gap-1 rounded-lg border border-dashed border-border p-3 text-xs text-ink-soft">
      {added.map((x) => (
        <p key={x}>{t(scanKeys.batch.later, "‘{term}’ not yet scanned · added {at}", { term: x, at: new Date(cat.head.at).toLocaleDateString(locale, { dateStyle: "medium" }) })}</p>
      ))}
      <Button variant="outline" size="sm" className="self-start" onClick={() => openWindow({ kind: "scans", at: `cat:${batch.trade}.${batch.country}` })}>
        {t(scanKeys.batch.catchUp, "Catch up: scan its GBPs on its terms now")}
      </Button>
    </div>
  );
}

/** An area's scan: who ranks there, most in the top 3 first, and the way on from it. */
function AreaRead({ scan, study }: { scan: RankScan; study: (area: string) => void }) {
  const t = useT();
  const [saving, setSaving] = useState(false);
  const read = useScanRead(scan.id);
  const [rivals, setRivals] = useState<{ name: string; solv: number | null; found: number; answered: number }[] | null>(null);
  const data = read.status === "ok" ? read.data : null;
  const key = data === null ? "" : `${data.scan.cells}`;
  useEffect(() => {
    if (data === null) return;
    let live = true;
    void readOf(data.read).then((code) => {
      if (!live) return;
      const names = new Map(data.read.places.map((p) => [p.id, p.name]));
      const all = code.rivals(Uint32Array.from(data.read.setup.terms.map((_, i) => i))) as [string, { solv: number | null; found: number; answered: number }][];
      setRivals(all.slice(0, 15).map(([id, f]) => ({ name: names.get(id) ?? id, ...f })));
    });
    return () => {
      live = false;
    };
    // `key` is what changes as it runs
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  return (
    <div className="flex flex-col gap-2">
      <p className="text-xs text-ink-soft">{t(scanKeys.area.answered, "{n} of {of} answered", { n: scan.cells, of: scan.of })}</p>
      {rivals !== null && (
        <ItemGroup className="divide-y divide-border rounded-panel border border-border">
          {rivals.map((r) => (
            <Item key={r.name} size="sm" role="listitem" className="flex-nowrap">
              <ItemContent className="min-w-0">
                <ItemTitle className="w-full truncate">{r.name}</ItemTitle>
              </ItemContent>
              <ItemActions className="text-xs tabular-nums">
                <span>{r.solv === null ? "–" : `SoLV ${Math.round(r.solv)}%`}</span>
                <span className="text-ink-soft">{`${r.found}/${r.answered}`}</span>
              </ItemActions>
            </Item>
          ))}
        </ItemGroup>
      )}
      <div className="flex flex-wrap gap-2">
        <Button variant="outline" size="sm" onClick={() => openWindow({ kind: "add", at: {} })}>
          {t(scanKeys.area.add, "Add a GBP here")}
        </Button>
        <Button
          variant="outline"
          size="sm"
          disabled={saving}
          onClick={() => {
            setSaving(true);
            // the circle holding every point and its cell: placement studies circles, a grid is a square of points
            void pointsOf(scan.setup)
              .then(({ points }) => {
                const radius_m = Math.ceil(Math.max(...points.map((p) => metresBetween(scan.setup.center, p))) + scan.setup.spacing_m! / 2); // a batch scans Maps, spaced
                const km = Number((radius_m / 1000).toFixed(1));
                return saveArea({ mode: "point", center: scan.setup.center, radius_m, city: null, area: { name: t(scanKeys.area.studyName, "Scan {id} × {km} km", { id: scan.id, km }), slug: `scan-${scan.id}`, saved: false } });
              })
              .then(study, (e: unknown) => notifyFailure(e, t))
              .finally(() => setSaving(false));
          }}
        >
          {t(scanKeys.area.study, "Study this area")}
        </Button>
      </div>
    </div>
  );
}
