"use client";

import { useResource } from "@evinvest/api/react";
import { Button, Count, IconButton, Item, ItemActions, ItemContent, ItemGroup, ItemTitle, Input, NativeSelect, NativeSelectOption, SectionLabel, Skeleton, Slider, Tabs, TabsList, TabsTrigger, Textarea, cn } from "@evinvest/uikit";
import { History as HistoryIcon, LayoutGrid, Lock, Map as MapIcon, Plus, Settings2, Sparkles, Upload, X } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import { BrandMark, HeadBadges, PublishDialog, STATE_NAME, VersionDiff, VersionRead, adoptRelease, categoryName, googleName, kit, normalized, openWindow, revertCategory, select, trades as tradesKeys, useBrands, useCategories } from "@/entities/gmb";
import { setMapView } from "@/features/placement-overlay";
import { Refused, api, ok } from "@/shared/api";
import { type Category, type CategoryMove, type Demand, type Excluded, type Gmb, type GoogleCategory, type Keyword, type KeywordIdea, type KeywordVolume, type State, type Tiers, type Why, scaleValues, stateValues } from "@/shared/api/schema";
import { type T, state, useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import { failureText } from "@/shared/ui/failure-text";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";
import { KitPool } from "@/views/kit";
import { metres, usePremises } from "@/entities/premises";

import { GoogleCategories, type Tier } from "./google-categories";
import { moves, settingsOf, useTiers, type Tiered } from "../model/tiers";
import { useSplit } from "./split";

const MAX_KEYWORDS = 50;
const SECTION = "flex flex-col gap-2";
const HINT = "font-normal tracking-normal normal-case";
/** STATE_TONE's, as a fill. */
const FILL: Record<State, string> = { verified: "bg-positive", verifying: "bg-accent-warn", suspended: "bg-accent-error", draft: "bg-ink-soft" };

const WHY_NAME = {
  edit: (t) => t(tradesKeys.history.edit, "Edited"),
  adopt: (t) => t(tradesKeys.history.adopt, "Adopted"),
  update: (t) => t(tradesKeys.history.update, "Updated"),
  revert: (t) => t(tradesKeys.history.revert, "Reverted"),
} satisfies Record<Why, (t: T) => string>;

/** What the category's studies read, as staged: its additional Google categories' weights possibly not given yet. */
type Draft = { additional: Tier[]; keywords: Keyword[]; excluded: Excluded; demand: Demand | null };
type Tile = "overview" | "definition" | "history" | "kit";

const draftOf = (c: Category): Draft => ({ additional: c.head.additional, keywords: c.head.keywords, excluded: c.head.excluded, demand: c.head.demand });

/** A set-up category: what holds it now, and what Google and its studies read; its history and its review kit's drafts beside. A page wide enough splits Overview beside the rest, as a GBP's window does. */
export function CategoryTab({ category, here, page }: { category: Category; here: readonly Gmb[]; page: boolean }) {
  const t = useT();
  const locale = useLocale();
  const [setBox, wide] = useSplit(page);
  const [tile, setTile] = useState<Tile>("overview");
  const [draft, setDraft] = useState<Draft | null>(null);
  const brands = useBrands();
  const areas = useAreasOf(category, here);
  const path = { params: { path: { trade: category.trade.id, country: category.country } } };
  const pool = useResource(api, "/categories/{trade}/{country}/kit", path);
  const history = useMoves(category);
  const base = draftOf(category);
  const staged = draft === null ? 0 : unapplied(base, draft);
  const nBrands = brands.status === "ok" ? brands.data.filter((b) => b.trade === category.trade.id && b.country === category.country).length : null;
  const label = {
    overview: (
      <>
        <LayoutGrid aria-hidden />
        {t(tradesKeys.overview, "Overview")}
        {nBrands !== null && areas !== null && <span className="font-mono text-xs text-ink-soft tabular-nums">{t(tradesKeys.overview.counts, "{brands} brands · {areas} areas", { brands: nBrands, areas: areas.length })}</span>}
      </>
    ),
    definition: (
      <>
        <Settings2 aria-hidden />
        {t(tradesKeys.definition, "Definition")}
        {staged > 0 && <span className="font-mono text-xs text-accent-warn tabular-nums">{t(tradesKeys.definition.unapplied, "{n} unapplied", { n: staged })}</span>}
      </>
    ),
    history: (
      <>
        <HistoryIcon aria-hidden />
        {t(tradesKeys.history, "History")}
        {history.status === "ok" && <Count count={history.data.moves.length} />}
      </>
    ),
    kit: (
      <>
        {t(kit.pane.drafts, "Drafts")}
        {pool.status === "ok" && <Count count={pool.data.drafts.length} />}
      </>
    ),
  } satisfies Record<Tile, ReactNode>;
  const body = (shown: Tile) => {
    switch (shown) {
      case "overview":
        return <Overview category={category} here={here} areas={areas} />;
      case "definition":
        return <Definition key={`${category.trade.id}.${category.country}`} category={category} areas={areas} base={base} draft={draft ?? base} staged={staged} setDraft={setDraft} />;
      case "history":
        return <History category={category} moves={history} />;
      case "kit":
        return (
          <div className="p-6">
            <KitPool trade={category.trade.id} country={category.country} />
          </div>
        );
    }
  };
  const strip = (tiles: readonly Tile[], value: Tile, className?: string) => (
    <Tabs value={value} onValueChange={(v) => setTile(v as Tile)} className={cn("shrink-0 justify-center border-b border-border py-0.5", className)}>
      <TabsList aria-label={t(tradesKeys.tiles, "Sections")} className="max-w-full overflow-x-auto">
        {tiles.map((x) => (
          <TabsTrigger key={x} value={x} className="flex-none">
            {label[x]}
          </TabsTrigger>
        ))}
      </TabsList>
    </Tabs>
  );
  const right: Tile = tile === "overview" ? "definition" : tile;
  return (
    <div ref={setBox} className="flex min-h-0 flex-1 flex-col">
      <Head category={category} onHistory={() => setTile("history")} />
      {wide ? (
        <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,36rem)_minmax(0,1fr)] grid-rows-[auto_minmax(0,1fr)]">
          <h3 className="flex items-center gap-2 border-b border-border px-4 text-sm font-semibold text-ink [&_svg]:size-4">
            {label.overview}
            <span className="flex-1" />
            <span className="text-xs font-normal text-ink-soft">{t(tradesKeys.overview.what, "what holds {category} now", { category: categoryName(category.trade, category.country, locale) })}</span>
          </h3>
          {strip(["definition", "history", "kit"], right, "border-l")}
          <section className="flex min-h-0 flex-col overflow-y-auto">{body("overview")}</section>
          <section className="flex min-h-0 flex-col overflow-y-auto border-l border-border">{body(right)}</section>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col">
          {strip(["overview", "definition", "history", "kit"], tile)}
          {body(tile)}
        </div>
      )}
    </div>
  );
}

/** Where its head stands, and Publish…; a newer release of the listing it came from, offered after its diff and never taken unasked. */
function Head({ category, onHistory }: { category: Category; onHistory: () => void }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const categories = useCategories();
  const [publishing, setPublishing] = useState(false);
  const [reviewing, setReviewing] = useState(false);
  const { lineage } = category;
  const upstream = lineage?.upstream ?? null;
  const update = async () => {
    if (upstream === null) throw new Error("an update with no newer release");
    try {
      await adoptRelease(category.trade.id, category.country, upstream);
      setReviewing(false);
      categories.reload();
    } catch (e) {
      notifyFailure(e, t);
    }
  };
  return (
    <div className="flex flex-col gap-2 border-b border-border px-6 py-2">
      <span className="flex flex-wrap items-center gap-2 text-sm">
        <span className="text-ink-soft">{t(tradesKeys.head, "Head")}</span>
        <Button variant="link" size="xs" onClick={onHistory} className="font-mono">
          {t(tradesKeys.head.at, "v{id} · {at}", { id: category.head.id, at: formatDateTime(category.head.at, locale) })}
        </Button>
        <HeadBadges category={category} />
        {lineage !== null && (
          <Button variant="link" size="xs" onClick={() => openWindow({ kind: "library", listing: lineage.listing })}>
            {t(tradesKeys.head.listingOpen, "its listing ↗")}
          </Button>
        )}
        <span className="flex-1" />
        <Button variant="outline" size={button("sm")} onClick={() => setPublishing(true)}>
          <Upload aria-hidden />
          {t(tradesKeys.release.open, "Publish…")}
        </Button>
      </span>
      {upstream !== null && lineage !== null && (
        <div className="flex flex-col gap-2 rounded-lg border border-accent-warn/40 bg-accent-warn/5 px-3 py-2">
          <span className="flex flex-wrap items-center gap-2 text-sm text-ink">
            <span className="min-w-0 flex-1">
              {lineage.edited
                ? t(tradesKeys.upstream.edited, "{listing} v{n} is out; yours is v{from}, edited since.", { listing: lineage.title, n: upstream.n, from: lineage.from.n })
                : t(tradesKeys.upstream.what, "{listing} v{n} is out; yours is v{from}.", { listing: lineage.title, n: upstream.n, from: lineage.from.n })}
            </span>
            <Button variant="outline" size={button("sm")} aria-pressed={reviewing} onClick={() => setReviewing(!reviewing)}>
              {t(tradesKeys.upstream.review, "Review diff")}
            </Button>
            {reviewing && (
              <Button size={button("sm")} onClick={() => void update()}>
                {t(tradesKeys.upstream.update, "Update to v{n}", { n: upstream.n })}
              </Button>
            )}
          </span>
          {upstream.notes !== "" && <p className="text-xs text-ink-soft">{upstream.notes}</p>}
          {reviewing && <VersionRead id={upstream.version}>{(v) => <VersionDiff from={category.head} to={v} />}</VersionRead>}
        </div>
      )}
      {lineage?.withdrawn === true && <p className="text-xs text-accent-warn">{t(tradesKeys.head.withdrawnWhat, "{listing} is withdrawn: no newer version will come of it.", { listing: lineage.title })}</p>}
      {publishing && <PublishDialog category={category} fork={null} onClose={() => setPublishing(false)} />}
    </div>
  );
}

/** Every move of its head, newest first; one off the head goes back with Revert, after its diff. */
function History({ category, moves }: { category: Category; moves: ReturnType<typeof useMoves> }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const categories = useCategories();
  const [open, setOpen] = useState<number | null>(null);
  if (moves.status === "loading") return <p className="p-6 text-sm text-ink-soft">{t(state.loading, "Loading…")}</p>;
  if (moves.status === "error") return <p className="p-6 text-sm text-accent-error">{failureText(moves.failure, t)}</p>;
  const revert = async (m: CategoryMove) => {
    try {
      await revertCategory(category.trade.id, category.country, m.to);
      setOpen(null);
      categories.reload();
      moves.reload();
    } catch (e) {
      notifyFailure(e, t);
    }
  };
  return (
    <ol className="flex flex-col divide-y divide-border p-6">
      {moves.data.moves.toSorted((a, b) => b.at.localeCompare(a.at)).map((m) => {
        const head = m.to === category.head.id;
        return (
          <li key={m.id} className="flex flex-col gap-2 py-2">
            <span className="flex items-center gap-3 text-sm">
              <span className="w-24 shrink-0 font-medium text-ink">{WHY_NAME[m.why](t)}</span>
              <span className="font-mono text-xs text-ink-soft tabular-nums">{m.from === null ? `v${m.to}` : `v${m.from} → v${m.to}`}</span>
              {m.listing_version !== null && <span className="text-xs text-ink-soft">{t(tradesKeys.history.library, "off the library")}</span>}
              <span className="flex-1" />
              <span className="text-xs text-ink-soft">{formatDateTime(m.at, locale)}</span>
              {head ? (
                <span className="w-20 text-right text-xs text-ink-soft">{t(tradesKeys.history.head, "the head")}</span>
              ) : (
                <Button variant="ghost" size={button("sm")} className="w-20" aria-pressed={open === m.id} onClick={() => setOpen(open === m.id ? null : m.id)}>
                  {t(tradesKeys.history.diff, "Diff")}
                </Button>
              )}
            </span>
            {open === m.id && (
              <div className="flex flex-col gap-2 pl-24">
                <VersionRead id={m.to}>{(v) => <VersionDiff from={category.head} to={v} />}</VersionRead>
                <Button size={button("sm")} className="self-start" onClick={() => void revert(m)}>
                  {t(tradesKeys.history.revertTo, "Revert to v{id}", { id: m.to })}
                </Button>
              </div>
            )}
          </li>
        );
      })}
    </ol>
  );
}

const useMoves = (c: Category) => useResource(api, "/categories/{trade}/{country}/history", { params: { path: { trade: c.trade.id, country: c.country } } });

/** An area of the category's country holding its GBPs or the caller's premises, with how many of each. */
type Held = { slug: string; name: string; gbps: number; premises: number };

/** The areas the category's GBPs or the caller's premises stand in, most GBPs first. */
function useAreasOf(category: Category, here: readonly Gmb[]): Held[] | null {
  const read = useResource(api, "/areas");
  const premises = usePremises();
  if (read.status !== "ok" || premises.status !== "ok") return null;
  return read.data.areas
    .filter((a) => a.country === category.country)
    .map((a) => ({
      slug: a.slug,
      name: a.name,
      gbps: here.filter((b) => b.location !== null && metres(b.location, a.center) <= a.radius_m).length,
      premises: premises.data.premises.filter((p) => metres(p.at, a.center) <= a.radius_m).length,
    }))
    .filter((a) => a.gbps + a.premises > 0)
    .toSorted((a, b) => b.gbps - a.gbps || b.premises - a.premises);
}

function Overview({ category, here, areas }: { category: Category; here: readonly Gmb[]; areas: Held[] | null }) {
  const t = useT();
  const brands = useBrands();
  const mine = brands.status === "ok" ? brands.data.filter((b) => b.trade === category.trade.id && b.country === category.country) : null;
  const brandless = here.filter((b) => b.brand_id === null);
  const byState = stateValues.map((s) => ({ state: s, gbps: here.filter((b) => b.state === s) })).filter((x) => x.gbps.length > 0);
  const row = "flex w-full items-center gap-3 border-t border-border py-2.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring";
  return (
    <div className="flex flex-col gap-6 p-6">
      <section className={SECTION}>
        <p className="flex items-baseline gap-2">
          <span className="text-3xl font-semibold text-ink tabular-nums">{here.length}</span>
          <span className="text-sm text-ink-soft">{t(tradesKeys.overview.gbps, "GBPs")}</span>
        </p>
        {here.length > 0 && (
          <>
            <span className="flex h-1.5 gap-0.5 overflow-hidden rounded-full">
              {byState.map(({ state, gbps }) => (
                <span key={state} className={FILL[state]} style={{ flexGrow: gbps.length }} />
              ))}
            </span>
            <span className="flex flex-wrap items-center gap-1.5">
              {byState.map(({ state, gbps }) => (
                <button
                  key={state}
                  type="button"
                  onClick={() => select(gbps.map((b) => b.id))}
                  className="flex items-center gap-1.5 rounded-full border border-border px-2 py-0.5 text-xs text-ink outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <span className={cn("size-1.5 rounded-full", FILL[state])} />
                  {STATE_NAME[state](t)} <span className="text-ink-soft tabular-nums">{gbps.length}</span>
                </button>
              ))}
              <span className="flex-1" />
              <span className="text-xs text-ink-soft">{t(tradesKeys.overview.chip, "a chip scopes the outline")}</span>
            </span>
          </>
        )}
      </section>

      <section className="flex flex-col">
        <SectionLabel as="h3" className="flex items-baseline gap-2 pb-2">
          {t(tradesKeys.overview.brands, "Brands")}
          <span className="flex-1" />
          <span className={HINT}>{t(tradesKeys.overview.brands.what, "name, logo and site its GBPs show")}</span>
        </SectionLabel>
        {mine !== null && mine.length === 0 && brandless.length === 0 && <p className="text-sm text-ink-soft">{t(tradesKeys.overview.brands.none, "No brand yet: a GBP's Profile names one.")}</p>}
        {(mine ?? []).map((b) => (
          <button key={b.id} type="button" onClick={() => openWindow({ kind: "brand", brand: b.id })} className={cn(row, "hover:bg-hover")}>
            <BrandMark brand={b} className="size-8" />
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="truncate text-sm font-medium text-ink">{b.name}</span>
              <span className="truncate font-mono text-xs text-ink-soft">{b.site}</span>
            </span>
            <span className="text-sm text-ink-soft tabular-nums">{t(tradesKeys.overview.brands.counts, "{gbps} GBPs · {photos} photos", { gbps: b.gmbs, photos: b.photos })}</span>
          </button>
        ))}
        {brandless.length > 0 && (
          <button type="button" onClick={() => select(brandless.map((b) => b.id))} className={cn(row, "hover:bg-accent-warn/5")}>
            <span className="size-8 shrink-0 rounded-md border border-dashed border-border" />
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="text-sm font-medium text-accent-warn">{t(tradesKeys.overview.brands.brandless, "No brand")}</span>
              <span className="text-xs text-ink-soft">{t(tradesKeys.overview.brands.brandless.what, "their profiles carry no logo nor site")}</span>
            </span>
            <span className="text-sm text-accent-warn tabular-nums">{t(tradesKeys.overview.brands.brandless.n, "{n} GBPs · give them one", { n: brandless.length })}</span>
          </button>
        )}
      </section>

      <section className="flex flex-col">
        <SectionLabel as="h3" className="flex items-baseline gap-2 pb-2">
          {t(tradesKeys.overview.areas, "Areas")}
          <span className="flex-1" />
          <span className={HINT}>{t(tradesKeys.overview.areas.what, "where its GBPs are · the map opens on its study")}</span>
        </SectionLabel>
        {areas !== null && areas.length === 0 && <p className="text-sm text-ink-soft">{t(tradesKeys.overview.areas.none, "None of its GBPs or your premises stands in an area yet: draw one on the map.")}</p>}
        {(areas ?? []).map((a) => (
          <AreaRow key={a.slug} category={category} area={a} />
        ))}
      </section>
    </div>
  );
}

/** An area's GBPs and premises, and what its study of the category's head holds: its competitors and how old, or what a pull lacks. */
function AreaRow({ category, area }: { category: Category; area: Held }) {
  const t = useT();
  const tiers = useTiers(area.slug, category, settingsOf(draftOf(category)));
  const held = tiers?.status === "ok" ? tiers.data : null;
  const competitors = held === null ? 0 : held.tiers.reduce((n, x) => n + x.competitors.length, 0);
  return (
    <div className="flex items-center gap-3 border-t border-border py-2">
      <span className="min-w-0 flex-1 truncate text-sm text-ink">{area.name}</span>
      <span className="text-sm text-ink-soft tabular-nums">
        {[area.gbps > 0 && t(tradesKeys.overview.areas.gbps, "{n} GBPs", { n: area.gbps }), area.premises > 0 && t(tradesKeys.overview.areas.premises, "{n} premises", { n: area.premises })].filter(Boolean).join(" · ")}
      </span>
      <span className={cn("w-52 text-right text-sm tabular-nums", held?.oldest === null ? "text-accent-warn" : "text-ink-soft")}>
        {tiers?.status === "error"
          ? failureText(tiers.failure, t)
          : held === null
            ? ""
            : held.oldest === null
              ? t(tradesKeys.overview.areas.unpulled, "not pulled · {n} searches lack", { n: held.lacking.first })
              : t(tradesKeys.overview.areas.held, "{n} competitors · {age} old", { n: competitors, age: age(held.oldest) })}
      </span>
      <Button variant="ghost" size="sm" onClick={() => setMapView({ area: area.slug, study: { kind: "head", trade: category.trade.id, country: category.country } })}>
        <MapIcon aria-hidden />
        {t(tradesKeys.overview.areas.map, "Map")}
      </Button>
    </div>
  );
}

/** "3 h", "2 d": since `at`, in its largest whole unit. */
function age(at: string): string {
  const s = (Date.now() - Date.parse(at)) / 1000;
  return s < 3600 ? `${Math.max(1, Math.floor(s / 60))} min` : s < 86_400 ? `${Math.floor(s / 3600)} h` : `${Math.floor(s / 86_400)} d`;
}

/** Edits staged against `base`: how many, by piece. */
function unapplied(base: Draft, d: Draft): number {
  const weights = (ks: readonly Keyword[]) => new Map(ks.map((k) => [k.text, k.weight]));
  const [was, now] = [weights(base.keywords), weights(d.keywords)];
  const keywords = [...now].filter(([k, w]) => was.get(k) !== w || !was.has(k)).length + [...was.keys()].filter((k) => !now.has(k)).length;
  const tiers = (ts: readonly Tier[]) => ts.map((x) => `${x.google.id}:${x.weight}`);
  const [tw, tn] = [tiers(base.additional), tiers(d.additional)];
  const additional = tn.filter((x) => !tw.includes(x)).length + tw.filter((x) => !tn.includes(x)).length || Number(tw.join() !== tn.join());
  const apart = (a: readonly string[], b: readonly string[]) => a.filter((x) => !b.includes(x)).length + b.filter((x) => !a.includes(x)).length;
  return keywords + additional + apart(base.excluded.words, d.excluded.words) + apart(base.excluded.types, d.excluded.types) + Number(JSON.stringify(base.demand) !== JSON.stringify(d.demand));
}

/** What Google and every study of the category read, staged until applied: the whole of it is PUT at once, a new version its head moves onto. */
function Definition({ category, areas, base, draft, staged, setDraft }: { category: Category; areas: Held[] | null; base: Draft; draft: Draft; staged: number; setDraft: (d: Draft | null) => void }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const categories = useCategories();
  const [refused, setRefused] = useState<string | null>(null);
  const [applying, setApplying] = useState(false);
  const { trade, country, head } = category;
  const lang = new Intl.DisplayNames([locale], { type: "language" }).of(head.lang) ?? head.lang;
  const name = categoryName(trade, country, locale);
  const change = (c: Partial<Draft>) => {
    setRefused(null);
    setDraft({ ...draft, ...c });
  };
  const unweighed = draft.additional.filter((a) => a.weight === null);
  const added = draft.additional.some((a) => !base.additional.some((b) => b.google.id === a.google.id));
  const [picked, setPicked] = useState<string | null>(null);
  const area = areas?.find((a) => a.slug === picked) ?? areas?.[0] ?? null;
  const headFiled = useTiers(area?.slug ?? null, category, settingsOf(base));
  const stagedFiled = useTiers(staged > 0 ? (area?.slug ?? null) : null, category, settingsOf(draft));
  const pulled = (x: Tiers | null) => (x?.oldest ?? null) === null ? null : x;
  const filed = { head: pulled(filedOf(headFiled)), staged: pulled(staged > 0 ? filedOf(stagedFiled) : filedOf(headFiled)) };
  const lacking = (x: Tiers) => x.lacking.expected ?? x.lacking.first;
  const [headRaw, stagedRaw] = [filedOf(headFiled), filedOf(stagedFiled)];
  const extra = headRaw !== null && stagedRaw !== null && staged > 0 ? Math.ceil(lacking(stagedRaw) - lacking(headRaw)) : 0;
  const apply = async () => {
    setApplying(true);
    try {
      await ok(
        api.PUT("/categories/{trade}/{country}", {
          params: { path: { trade: trade.id, country } },
          body:
            settingsOf(draft) ??
            (() => {
              throw new Error("a tier unweighed: Apply is disabled until each has a weight");
            })(),
        }),
      );
      setDraft(null);
      categories.reload();
    } catch (e) {
      if (!(e instanceof Refused)) throw e;
      if (e.failure.code !== "unauthenticated") setRefused(failureText(e.failure, t));
    } finally {
      setApplying(false);
    }
  };

  return (
    <div className="@container flex flex-1 flex-col">
      <div className="grid grid-cols-[minmax(0,1fr)] gap-8 p-6 @4xl:grid-cols-2">
        <div className="flex flex-col gap-6">
          <Heading title={t(tradesKeys.definition.google, "To Google")} what={t(tradesKeys.definition.google.what, "What its GBPs are filed under and scanned on.")} />
          <section className={SECTION}>
            <SectionLabel as="h4" className="flex items-baseline gap-2">
              {t(tradesKeys.google.categories, "Google categories")}
              <span className="flex-1" />
              <span className={HINT}>{t(tradesKeys.google.where, "typed into Google's form in {lang}", { lang })}</span>
            </SectionLabel>
            <p className="text-sm text-ink">{t(tradesKeys.google.primaryIs, "Primary: {trade}, the trade itself", { trade: googleName(trade, locale) })}</p>
            <GoogleCategories country={country} lang={head.lang} trade={trade} additional={draft.additional} setAdditional={(additional) => change({ additional })} />
          </section>
          <Keywords country={country} lang={lang} primary={normalized(googleName(trade, head.lang))} keywords={draft.keywords} set={(keywords) => change({ keywords })} />
        </div>
        <div className="flex flex-col gap-6">
          <Heading title={t(tradesKeys.definition.placement, "To placement")} what={t(tradesKeys.definition.placement.what, "What every area's study of it is built from. The map's sliders try other weights for one view.")} />
          <Competitors
            trade={trade}
            additional={draft.additional}
            set={(additional) => change({ additional })}
            over={<FiledOver areas={areas} area={area} pick={setPicked} filed={filedOf(stagedFiled) ?? filedOf(headFiled)} failed={[headFiled, stagedFiled]} />}
            count={(google) => {
              const n = (x: Tiers | null) => x?.tiers.find((tier) => tier.name === googleName(google, head.lang))?.competitors.length;
              return <WasNow was={n(filed.head)} now={n(filed.staged)} />;
            }}
          />
          <ExcludedEditor excluded={draft.excluded} set={(excluded) => change({ excluded })} count={<WasNow was={filed.head?.excluded.length} now={filed.staged?.excluded.length} />} />
          {staged > 0 && filed.head !== null && filed.staged !== null && area !== null && <Moved area={area.name} moved={moves(filed.head, filed.staged)} />}
          <DemandEditor demand={draft.demand} set={(demand) => change({ demand })} />
        </div>
      </div>
      {(staged > 0 || refused !== null) && (
        <div className="sticky bottom-0 mt-auto flex flex-wrap items-center justify-end gap-3 border-t border-border bg-background px-6 py-3">
          <span className="flex min-w-0 basis-full flex-col @md:flex-1 @md:basis-0">
            <span className="text-sm font-semibold text-ink tabular-nums">{t(tradesKeys.definition.unapplied, "{n} unapplied", { n: staged })}</span>
            {refused !== null ? (
              <span className="text-xs text-accent-error">{refused}</span>
            ) : unweighed.length > 0 ? (
              <span className="text-xs text-accent-warn">{t(tradesKeys.definition.unweighed, "Weigh {categories}'s tier first: a weight is a person's to give", { categories: unweighed.map((a) => googleName(a.google, locale)).join(", ") })}</span>
            ) : (
              <span className="text-xs text-ink-soft">
                {[t(tradesKeys.definition.applies, "rebuilds the studies of {category}'s pulled areas from what is held · no search bought", { category: name }), extra > 0 && area !== null
                    ? t(tradesKeys.definition.applies.extra, "the next pull of {area} buys ≈ {n} more searches", { area: area.name, n: extra })
                    : added && t(tradesKeys.definition.applies.added, "a Google category added: the next pull buys its sweep")].filter(Boolean).join(" · ")}
              </span>
            )}
          </span>
          <Button variant="ghost" size={button("sm")} onClick={() => { setRefused(null); setDraft(null); }}>
            {t(tradesKeys.definition.discard, "Discard")}
          </Button>
          <Button size={button("sm")} disabled={applying || staged === 0 || unweighed.length > 0} onClick={() => void apply()}>
            {t(tradesKeys.definition.apply, "Apply")}
          </Button>
        </div>
      )}
    </div>
  );
}

const filedOf = (t: Tiered | null) => (t?.status === "ok" ? t.data : null);

/** Which area the counts are of, and how many competitors it holds. */
function FiledOver({ areas, area, pick, filed, failed }: { areas: Held[] | null; area: Held | null; pick: (slug: string) => void; filed: Tiers | null; failed: (Tiered | null)[] }) {
  const t = useT();
  const refused = failed.find((f) => f?.status === "error");
  if (areas === null) return null;
  if (area === null) return <span>{t(tradesKeys.competitors.noArea, "no area holds its GBPs or your premises: its counts need one")}</span>;
  return (
    <span className="flex items-center gap-1.5">
      <NativeSelect size="sm" value={area.slug} onChange={(e) => pick(e.currentTarget.value)} aria-label={t(tradesKeys.competitors.area, "Counted in")}>
        {areas.map((a) => (
          <NativeSelectOption key={a.slug} value={a.slug}>
            {a.name}
          </NativeSelectOption>
        ))}
      </NativeSelect>
      {refused?.status === "error" ? (
        <span className="text-accent-error">{failureText(refused.failure, t)}</span>
      ) : (
        filed !== null && (filed.oldest === null ? t(tradesKeys.competitors.unpulled, "not pulled: nothing to count") : t(tradesKeys.competitors.held, "{n} competitors", { n: filed.tiers.reduce((n, x) => n + x.competitors.length, 0) + filed.excluded.length }))
      )}
    </span>
  );
}

/** `was`, or `was → now` once a staged edit moves it. */
function WasNow({ was, now }: { was: number | undefined; now: number | undefined }) {
  if (was === undefined && now === undefined) return null;
  const moved = now !== undefined && now !== (was ?? 0);
  return (
    <span className="w-16 shrink-0 text-right font-mono text-xs text-ink-soft tabular-nums">
      {moved ? (
        <>
          {was ?? 0} <span className="text-accent-warn">→ {now}</span>
        </>
      ) : (
        (was ?? now)
      )}
    </span>
  );
}

/** Who a staged edit moves out of a tier or Excluded, and in. */
function Moved({ area, moved }: { area: string; moved: ReturnType<typeof moves> }) {
  const t = useT();
  if (moved.length === 0) return null;
  const names = (ns: string[]) => [...ns.slice(0, 2).map((n) => `“${n}”`), ...(ns.length > 2 ? [`+${ns.length - 2}`] : [])].join(", ");
  return (
    <ul className="flex flex-col gap-1 rounded-md border border-accent-info/40 bg-accent-info/5 px-3 py-2 text-xs text-ink">
      {moved.flatMap(({ tier, left, joined }) => {
        const what = tier ?? t(tradesKeys.excluded, "Excluded");
        return [
          left.length > 0 && <li key={`${what}-left`}>{t(tradesKeys.moved.left, "{n} of {area}'s {tier} leave: {names}", { n: left.length, area, tier: what, names: names(left) })}</li>,
          joined.length > 0 && <li key={`${what}-joined`}>{t(tradesKeys.moved.joined, "{n} join {area}'s {tier}: {names}", { n: joined.length, area, tier: what, names: names(joined) })}</li>,
        ];
      })}
    </ul>
  );
}

function Heading({ title, what }: { title: string; what: string }) {
  return (
    <hgroup className="flex flex-col gap-0.5">
      <h3 className="text-sm font-semibold text-ink">{title}</h3>
      <p className="text-xs text-ink-soft">{what}</p>
    </hgroup>
  );
}

/** A weight from 0, its slider to 2 or past it; 0 is none: `null`. */
function Weight({ label, value, set, locked }: { label: string; value: number | null; set?: (w: number | null) => void; locked?: boolean }) {
  return (
    <span className="flex w-44 shrink-0 items-center gap-2">
      {locked === true || set === undefined ? (
        <Lock aria-hidden className="ml-auto size-3 text-ink-faint" />
      ) : (
        <Slider min={0} max={Math.max(2, Math.ceil(value ?? 0))} step={0.05} value={value ?? 0} onValueChange={(w) => set(w === 0 ? null : w)} aria-label={label} className={cn(value === null && "opacity-40")} />
      )}
      <span className={cn("w-9 shrink-0 text-right font-mono text-xs tabular-nums", value === null ? "text-ink-soft" : "text-ink")}>{value === null ? "–" : value < 0.01 ? value.toPrecision(2) : value.toFixed(2)}</span>
    </span>
  );
}

/** What Google Ads says of a keyword in the category's country. */
type Searched = { volume: number | null; competition: number | null };

/**
 * Its keywords and their weights, with what Google Ads says of each in `country`: what is held read free, the rest asked
 * when pressed at its price. A weight derived from volume is the keyword's searches over the reference's, the person's
 * to move after.
 */
function Keywords({ country, lang, primary, keywords, set }: { country: Category["country"]; lang: string; primary: string; keywords: readonly Keyword[]; set: (k: Keyword[]) => void }) {
  const t = useT();
  const locale = useLocale();
  const size = useControlSize();
  const button = useButtonSize();
  const tokens = useTokens();
  const spend = useSpendConfirm();
  const [typed, setTyped] = useState("");
  const [known, setKnown] = useState<ReadonlyMap<string, Searched>>(new Map());
  const [ideas, setIdeas] = useState<KeywordIdea[] | null>(null);
  const [asking, setAsking] = useState(false);
  const texts = keywords.map((k) => k.text);
  const seeds = [primary, ...keywords.filter((k) => k.text !== primary).toSorted((a, b) => (b.weight ?? 0) - (a.weight ?? 0)).map((k) => k.text)].slice(0, 20);
  const learn = (vs: readonly KeywordVolume[]) => setKnown((m) => new Map([...m, ...vs.map((v) => [normalized(v.keyword), { volume: v.volume, competition: v.competition }] as const)]));
  const asked = async (what: "volumes" | "ideas", buy: boolean) => {
    if (what === "volumes") return learn((await ok(api.POST("/keywords/volumes", { body: { keywords: texts, country, buy } }))).volumes);
    const r = await ok(api.POST("/keywords/ideas", { body: { keywords: seeds, country, buy } }));
    learn(r.ideas);
    setIdeas(r.ideas);
  };
  const key = JSON.stringify([texts.toSorted(), country]);
  useEffect(() => {
    let live = true;
    const unheld = (e: unknown) => {
      if (!(e instanceof Refused && e.failure.code === "not_found")) notifyFailure(e, t); // not held: asked when pressed
    };
    void ok(api.POST("/keywords/volumes", { body: { keywords: texts, country, buy: false } })).then((r) => {
      if (live) learn(r.volumes);
    }, unheld);
    void ok(api.POST("/keywords/ideas", { body: { keywords: seeds, country, buy: false } })).then((r) => {
      if (!live) return;
      learn(r.ideas);
      setIdeas(r.ideas);
    }, unheld);
    return () => {
      live = false;
    };
    // the keywords and the country are what it reads
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  const price = (what: "volumes" | "ideas") => (tokens.status === "ok" ? tokens.data.prices[`keywords.${what}`] : undefined);
  const ask = (what: "volumes" | "ideas") =>
    void spend.ask(price(what), async () => {
      setAsking(true);
      try {
        await asked(what, true);
      } catch (e) {
        notifyFailure(e, t);
      } finally {
        setAsking(false);
      }
    });
  const reference = known.get(primary)?.volume ?? null;
  const ratio = (v: number) => (reference === null || reference === 0 || v === 0 ? null : Number((v / reference).toPrecision(2)));
  const weighed = (k: Keyword): Keyword => {
    const v = known.get(k.text)?.volume ?? null;
    return k.text === primary || k.weight === null || v === null ? k : { ...k, weight: ratio(v) };
  };
  const compact = new Intl.NumberFormat(locale, { notation: "compact" });
  const searched = (v: number | null | undefined) => (v === undefined ? "" : v === null ? "–" : t(tradesKeys.keywords.volume, "{n}/mo", { n: compact.format(v) }));
  const fresh = (ideas ?? []).filter((i) => !texts.includes(normalized(i.keyword)));
  const full = keywords.length >= MAX_KEYWORDS;
  const unknown = texts.filter((x) => !known.has(x)).length; // one ask is one task, priced alike for 1 keyword or all, and asked of all so the set opened next is held
  return (
    <section className={SECTION}>
      {spend.dialog}
      <SectionLabel as="h4" className="flex items-baseline gap-2">
        {t(tradesKeys.keywords.weight, "Keywords · weight")}
        <span className="flex-1" />
        <span className={cn(HINT, "font-mono tabular-nums")}>
          {lang} · {keywords.length} / {MAX_KEYWORDS}
        </span>
      </SectionLabel>
      <ul className="flex flex-col divide-y divide-border">
        {keywords.map((k) => {
          const isReference = k.text === primary;
          return (
            <li key={k.text} className={cn("flex min-h-(--control-h-sm) flex-wrap items-center gap-x-3 text-sm", k.weight === null && "bg-accent-warn/5")}>
              <span className={cn("min-w-0 basis-full truncate @md:flex-1 @md:basis-0", k.weight === null ? "text-accent-warn" : "text-ink")}>
                {k.text}
                {isReference && <span className="ml-2 text-xs text-ink-soft">{t(tradesKeys.keywords.reference, "the primary's name · the reference")}</span>}
                {k.weight === null && <span className="ml-2 text-xs">{t(tradesKeys.keywords.unscored, "scanned, not scored")}</span>}
              </span>
              <span className="w-14 shrink-0 text-right text-xs text-ink-soft tabular-nums">{searched(known.get(k.text)?.volume)}</span>
              <Weight label={t(tradesKeys.keywords.weigh, "Weight of {keyword}", { keyword: k.text })} value={k.weight} locked={isReference} set={(w) => set(keywords.map((x) => (x.text === k.text ? { ...x, weight: w } : x)))} />
              {isReference ? (
                <span className="size-4" />
              ) : (
                <IconButton size="sm" aria-label={t(tradesKeys.keywords.remove, "Remove {keyword}", { keyword: k.text })} onClick={() => set(keywords.filter((x) => x.text !== k.text))}>
                  <X aria-hidden />
                </IconButton>
              )}
            </li>
          );
        })}
      </ul>
      <span className="flex flex-wrap items-center gap-2">
        {unknown === 0 ? (
          <span className="text-xs text-ink-soft">{t(tradesKeys.keywords.volumes.held, "every keyword's monthly searches held")}</span>
        ) : (
          <Button variant="outline" size={button("xs")} disabled={asking || price("volumes") === undefined} onClick={() => ask("volumes")}>
            {t(tradesKeys.keywords.volumes, "Monthly searches of {count} · {n}", { count: unknown, n: price("volumes") === undefined ? "…" : usd(price("volumes")!) })}
          </Button>
        )}
        <Button variant="outline" size={button("xs")} disabled={reference === null || reference === 0} onClick={() => set(keywords.map(weighed))}>
          {t(tradesKeys.keywords.byVolume, "Weigh by searches")}
        </Button>
        <span className="text-xs text-ink-soft">
          {reference === null || reference === 0
            ? t(tradesKeys.keywords.byVolume.none, "needs the searches of {reference}, the reference", { reference: primary })
            : t(tradesKeys.keywords.byVolume.what, "each scored keyword: its searches over {reference}'s", { reference: primary })}
        </span>
      </span>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const added = [...new Set(typed.split(",").map(normalized).filter((k) => k !== "" && !keywords.some((x) => x.text === k)))];
          if (added.length > 0) set([...keywords, ...added.map((text) => ({ text, weight: null }))]);
          setTyped("");
        }}
      >
        <Input size={size} value={typed} onChange={(e) => setTyped(e.target.value)} placeholder={t(tradesKeys.keywords.add, "Add a keyword in {lang} — no city: the grid point is the place", { lang })} aria-label={t(tradesKeys.keywords.add, "Add a keyword in {lang} — no city: the grid point is the place", { lang })} />
      </form>
      <p className="text-xs text-ink-soft">{t(tradesKeys.keywords.why, "Every GBP of the category is scanned on these. Placement scores a competitor by how it ranks for each, weighed so; a keyword with no weight is scanned, not scored.")}</p>
      <span className="flex flex-wrap items-center gap-2 text-sm font-medium text-ink">
        <Sparkles aria-hidden className="size-4" />
        {t(tradesKeys.keywords.suggested, "Suggested keywords")}
        <span className="flex-1" />
        <Button variant="outline" size={button("xs")} disabled={asking || price("ideas") === undefined} onClick={() => ask("ideas")}>
          {t(tradesKeys.keywords.suggest, "Ask Google Ads · {n}", { n: price("ideas") === undefined ? "…" : usd(price("ideas")!) })}
        </Button>
      </span>
      {asking && <Skeleton className="h-16" />}
      {fresh.length > 0 && (
        <ItemGroup className="divide-y divide-border rounded-panel border border-border">
          {fresh.map((i) => (
            <Item key={i.keyword} size="sm" role="listitem" title={i.why}>
              <ItemContent className="min-w-0">
                <ItemTitle className="w-full truncate">{i.keyword}</ItemTitle>
              </ItemContent>
              <ItemActions>
              {i.competition !== null && <span className="text-xs text-ink-soft tabular-nums">{t(tradesKeys.keywords.competition, "competition {n}", { n: i.competition })}</span>}
              <span className="w-14 shrink-0 text-right text-xs text-ink-soft tabular-nums">{searched(i.volume)}</span>
              <IconButton
                size="sm"
                disabled={full}
                aria-label={t(tradesKeys.keywords.take, "Add {keyword}", { keyword: i.keyword })}
                onClick={() => set([...keywords, { text: normalized(i.keyword), weight: i.volume === null ? null : ratio(i.volume) }])}
              >
                <Plus aria-hidden />
              </IconButton>
              </ItemActions>
            </Item>
          ))}
        </ItemGroup>
      )}
      {ideas !== null && fresh.length === 0 && <p className="text-xs text-ink-soft">{t(tradesKeys.keywords.suggested.none, "Every suggestion is among its keywords.")}</p>}
    </section>
  );
}

/** Its tiers, derived: the primary's, then one per additional Google category in order, each weighed against the primary. */
function Competitors({ trade, additional, set, over, count }: { trade: GoogleCategory; additional: readonly Tier[]; set: (t: Tier[]) => void; over: ReactNode; count: (tier: GoogleCategory) => ReactNode }) {
  const t = useT();
  const locale = useLocale();
  return (
    <section className={SECTION}>
      <SectionLabel as="h4" className="flex items-baseline gap-2">
        {t(tradesKeys.competitors, "Competitors")}
        <span className="flex-1" />
        <span className={HINT}>{t(tradesKeys.competitors.what, "one tier per Google category")}</span>
      </SectionLabel>
      <div className="flex items-center gap-2 text-xs text-ink-soft">{over}</div>
      <ol className="flex flex-col divide-y divide-border">
        <TierRow n={1} name={googleName(trade, locale)} kind={t(tradesKeys.competitors.primary, "primary")} what={t(tradesKeys.competitors.primary.what, "what searching its name or a keyword finds")}>
          <Weight label={t(tradesKeys.competitors.reference, "the reference")} value={1} locked />
          {count(trade)}
        </TierRow>
        {additional.map((a, i) => (
          <TierRow key={a.google.id} n={i + 2} name={googleName(a.google, locale)} kind={t(tradesKeys.competitors.additional, "additional")} what={a.weight === null ? t(tradesKeys.competitors.unweighed, "not weighed yet: give it a weight") : t(tradesKeys.competitors.additional.what, "what searching its name finds")} warn={a.weight === null}>
            <Weight label={t(tradesKeys.competitors.weigh, "Weight of one {tier}", { tier: googleName(a.google, locale) })} value={a.weight} set={(w) => set(additional.map((x, j) => (j === i ? { ...x, weight: w } : x)))} />
            {count(a.google)}
          </TierRow>
        ))}
      </ol>
      <p className="text-xs text-ink-soft">{t(tradesKeys.competitors.order, "First match wins, in this order. A Google category added on the left is a tier here.")}</p>
    </section>
  );
}

function TierRow({ n, name, kind, what, warn, children }: { n: number; name: string; kind: string; what: string; warn?: boolean; children: ReactNode }) {
  return (
    <li className="flex items-center gap-3 py-2">
      <span className="w-4 shrink-0 text-right font-mono text-xs text-ink-soft tabular-nums">{n}</span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-center gap-2">
          <span className="truncate text-sm font-semibold text-ink">{name}</span>
          <span className="rounded-full border border-border px-1.5 text-caption text-ink-soft">{kind}</span>
        </span>
        <span className={cn("text-xs", warn === true ? "text-accent-warn" : "text-ink-soft")}>{what}</span>
      </span>
      {children}
    </li>
  );
}

function ExcludedEditor({ excluded, set, count }: { excluded: Excluded; set: (e: Excluded) => void; count: ReactNode }) {
  const t = useT();
  return (
    <section className={SECTION}>
      <SectionLabel as="h4" className="flex items-baseline gap-2">
        {t(tradesKeys.excluded, "Excluded")}
        <span className="flex-1" />
        <span className={HINT}>{t(tradesKeys.excluded.what, "never a competitor: checked before any tier")}</span>
        {count}
      </SectionLabel>
      <Chips
        values={excluded.words}
        set={(words) => set({ ...excluded, words })}
        clean={normalized}
        label={t(tradesKeys.excluded.words, "Words in a place's name")}
        placeholder={t(tradesKeys.excluded.words.add, "a word, Enter")}
      />
      <Chips
        values={excluded.types}
        set={(types) => set({ ...excluded, types })}
        clean={(s) => s.trim().toLowerCase()}
        mono
        label={t(tradesKeys.excluded.types, "Places types, as a place's primary")}
        placeholder={t(tradesKeys.excluded.types.add, "hardware_store, Enter")}
      />
    </section>
  );
}

function Chips({ values, set, clean, label, placeholder, mono }: { values: readonly string[]; set: (v: string[]) => void; clean: (s: string) => string; label: string; placeholder: string; mono?: boolean }) {
  const t = useT();
  const [typed, setTyped] = useState("");
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-ink-soft">{label}</span>
      <form
        className="flex flex-wrap items-center gap-1.5"
        onSubmit={(e) => {
          e.preventDefault();
          const fresh = [...new Set(typed.split(",").map(clean).filter((w) => w !== "" && !values.includes(w)))];
          if (fresh.length > 0) set([...values, ...fresh]);
          setTyped("");
        }}
      >
        {values.map((v) => (
          <span key={v} className={cn("flex items-center gap-1 rounded-md bg-hover py-0.5 pr-1 pl-2 text-xs text-ink", mono === true && "font-mono")}>
            {v}
            <IconButton size="sm" aria-label={t(tradesKeys.excluded.remove, "Remove {value}", { value: v })} onClick={() => set(values.filter((x) => x !== v))}>
              <X aria-hidden />
            </IconButton>
          </span>
        ))}
        <input value={typed} onChange={(e) => setTyped(e.target.value)} placeholder={placeholder} aria-label={label} className={cn("min-w-32 flex-1 bg-transparent px-1 py-0.5 text-xs text-ink outline-none placeholder:text-ink-faint", mono === true && "font-mono")} />
      </form>
    </div>
  );
}

/** Its demand surface: an expression over the grid's columns and its own derived ones, and heat layers of its own; `null`, none. */
function DemandEditor({ demand, set }: { demand: Demand | null; set: (d: Demand | null) => void }) {
  const t = useT();
  const size = useControlSize();
  const button = useButtonSize();
  return (
    <section className={SECTION}>
      <SectionLabel as="h4" className="flex items-baseline gap-2">
        {t(tradesKeys.demand, "Demand")}
        <span className="flex-1" />
        <span className={HINT}>{t(tradesKeys.demand.what, "per cell of the country's grid")}</span>
      </SectionLabel>
      {demand === null ? (
        <span className="flex items-center gap-3">
          <span className="flex-1 text-sm text-ink-soft">{t(tradesKeys.demand.none, "No demand surface.")}</span>
          <Button variant="outline" size={button("sm")} onClick={() => set({ expr: "", columns: [], layers: [] })}>
            <Plus aria-hidden />
            {t(tradesKeys.demand.add, "Demand")}
          </Button>
        </span>
      ) : (
        <>
          <Textarea size={size} value={demand.expr} onChange={(e) => set({ ...demand, expr: e.target.value })} rows={3} aria-label={t(tradesKeys.demand.expr, "Expression")} placeholder="homes * (0.6 + old_share)" className="font-mono text-xs" />
          <span className="text-xs text-ink-soft">{t(tradesKeys.demand.columns, "Derived columns, in order: what the expression reads beside the grid's")}</span>
          {demand.columns.map((c, i) => (
            <span key={i} className="flex items-center gap-1.5">
              <Input value={c.name} onChange={(e) => set({ ...demand, columns: demand.columns.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)) })} aria-label={t(tradesKeys.demand.column.name, "Column name")} placeholder="old_share" size="sm" className="w-32 font-mono" />
              <span className="text-ink-soft">=</span>
              <Input value={c.expr} onChange={(e) => set({ ...demand, columns: demand.columns.map((x, j) => (j === i ? { ...x, expr: e.target.value } : x)) })} aria-label={t(tradesKeys.demand.column.expr, "Column expression")} size="sm" className="flex-1 font-mono" />
              <Remove label={t(tradesKeys.demand.column.remove, "Remove column {name}", { name: c.name })} onClick={() => set({ ...demand, columns: demand.columns.filter((_, j) => j !== i) })} />
            </span>
          ))}
          <span className="text-xs text-ink-soft">{t(tradesKeys.demand.layers, "Heat layers it adds to the country's")}</span>
          {demand.layers.map((l, i) => {
            const edit = (c: Partial<Demand["layers"][number]>) => set({ ...demand, layers: demand.layers.map((x, j) => (j === i ? { ...x, ...c } : x)) });
            return (
              <span key={i} className="flex flex-col gap-1 rounded-md border border-border p-2">
                <span className="flex items-center gap-1.5">
                  <Input value={l.name} onChange={(e) => edit({ name: e.target.value })} aria-label={t(tradesKeys.demand.layer.name, "Layer name")} placeholder={t(tradesKeys.demand.layer.name, "Layer name")} size="sm" className="flex-1" />
                  <NativeSelect size="sm" value={l.scale} onChange={(e) => edit({ scale: e.currentTarget.value as (typeof scaleValues)[number] })} aria-label={t(tradesKeys.demand.layer.scale, "Scale")}>
                    {scaleValues.map((s) => (
                      <NativeSelectOption key={s} value={s}>
                        {s}
                      </NativeSelectOption>
                    ))}
                  </NativeSelect>
                  <Remove label={t(tradesKeys.demand.layer.remove, "Remove layer {name}", { name: l.name })} onClick={() => set({ ...demand, layers: demand.layers.filter((_, j) => j !== i) })} />
                </span>
                <Input value={l.expr} onChange={(e) => edit({ expr: e.target.value })} aria-label={t(tradesKeys.demand.layer.expr, "Layer expression")} size="sm" className="font-mono" />
                <Input value={l.note} onChange={(e) => edit({ note: e.target.value })} aria-label={t(tradesKeys.demand.layer.note, "Note")} placeholder={t(tradesKeys.demand.layer.note, "Note")} size="sm" />
              </span>
            );
          })}
          <span className="flex flex-wrap gap-1.5">
            <Button variant="ghost" size={button("sm")} onClick={() => set({ ...demand, columns: [...demand.columns, { name: "", expr: "" }] })}>
              <Plus aria-hidden />
              {t(tradesKeys.demand.column.add, "Column")}
            </Button>
            <Button variant="ghost" size={button("sm")} onClick={() => set({ ...demand, layers: [...demand.layers, { name: "", expr: "", scale: "percentile", note: "" }] })}>
              <Plus aria-hidden />
              {t(tradesKeys.demand.layer.add, "Layer")}
            </Button>
            <span className="flex-1" />
            <Button variant="ghost" size={button("sm")} onClick={() => set(null)}>
              {t(tradesKeys.demand.remove, "Drop the demand surface")}
            </Button>
          </span>
        </>
      )}
    </section>
  );
}

function Remove({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <IconButton size="sm" aria-label={label} tooltip={label} onClick={onClick}>
      <X aria-hidden />
    </IconButton>
  );
}
