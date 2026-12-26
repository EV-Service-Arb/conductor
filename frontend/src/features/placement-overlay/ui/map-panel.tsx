"use client";

import { type Resource, useResource } from "@evinvest/api/react";
import { Button, Count, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, FieldLabel, IconButton, Input, NativeSelect, NativeSelectGroup, NativeSelectOption, Slider, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { Car, ChevronRight, Crosshair, Eye, EyeOff, Flame, Grid3x3, MapPin, Settings2, SquareDashed, Store, TriangleAlert, Upload, Users, Wallet, Waves, X } from "lucide-react";
import { type ComponentType, type ReactNode, useEffect, useId, useState } from "react";
import { PANEL } from "@config";

import { categoryName, closeWindow, covers, draftAt, googleName, openWindow, useCategories, useRelease, useScope, useShown } from "@/entities/gmb";
import type { Area, Category, CategoryVersion, Country, GoogleCategory, PublishedStudy, PullQuote, Via } from "@/shared/api/schema";
import { useMe } from "@/entities/session";
import { Refused, api, ok } from "@/shared/api";
import { formatDateTime } from "@/shared/lib/format";
import { notifyFailure } from "@/shared/ui/notify";
import { FundOffer } from "@/shared/ui/fund";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import { type T, useLocale, useT, placement as placementKeys, state, hotbar } from "@/shared/i18n";
import { type Base, setBase, showPlaces, useBase, usePlacesShown } from "@/shared/map";

import {
  type Ages,
  type Data,
  type Layer,
  type Left,
  type Legend,
  type MapView,
  type Placement,
  type Query,
  type Reach,
  type Refusal,
  type Studied,
  type Sweep,
  clearSweep,
  parseStudy,
  pull,
  setMapView,
  setOlder,
  setReach,
  studiable,
  studyText,
  sweep,
  tiersShown,
  useMapView,
  usePlacement,
  useStudied,
} from "../model/placement";

const LAYOUT = {
  column: "flex w-80 flex-col",
  columns: "grid w-160 grid-cols-2 gap-x-2",
} satisfies Record<typeof PANEL.mapPanel, string>;

/** The leading trade layers (Demand, Underserved) and location layers (Population, income, cars) a row each; the rest under More. */
const FEATURED = { trade: 2, location: 3 };
const ICONS: Record<string, ComponentType<{ className?: string }>> = { demand: Flame, "underserved-demand": Crosshair, population: Users, "standard-of-living-yr": Wallet, "estimated-cars": Car };

const FROM_NAME = {
  pick: (t) => t(placementKeys.from.pick, "your pick"),
  scope: (t) => t(placementKeys.from.scope, "scope"),
} satisfies Record<"pick" | "scope", (t: T) => string>;

const STUDIES_NAME = {
  scope: (t) => t(placementKeys.studies.scope, "In scope"),
  category: (t) => t(placementKeys.studies.category, "Other categories"),
} satisfies Record<"scope" | "category", (t: T) => string>;

const REFUSAL = {
  another_country: (t) => t(placementKeys.refused.country, "The area is in another country than the category"),
  unstudied: (t) => t(placementKeys.refused.unstudied, "Placement does not study this category here"),
} satisfies Record<Refusal, (t: T) => string>;

/** The hotbar's Map panel: the study (a category over an area), its heat, the overlays, what the data is, and the base. */
export function MapPanel() {
  const t = useT();
  const placement = usePlacement();
  const view = useMapView();
  const studied = useStudied(view);
  const base = useBase();
  const places = usePlacesShown();
  const me = useMe();
  const coverage = useShown()?.key.kind === "coverage";

  const ok = placement.status === "ok" ? placement : null;
  const data = ok?.data ?? null;
  const legend = ok?.legend ?? null;
  const refused = ok?.refused ?? null;
  // why the trade overlays draw nothing, whatever their eye says
  const untraded =
    studied.status === "ok" && studied.area === null
      ? t(placementKeys.noArea, "no area picked")
      : refused !== null && "refused" in refused
        ? REFUSAL[refused.refused](t)
        : view.study === null
          ? t(placementKeys.pickTrade, "pick a trade")
          : data !== null && data.trade === null
            ? t(placementKeys.noCompetitors, "no competitor bought yet")
            : null;

  return (
    <div className="flex max-h-[70vh] flex-col overflow-y-auto py-1 text-body-s">
      {placement.status === "loading" && <Note>{t(state.loading, "Loading…")}</Note>}
      {placement.status === "unconnected" && <Note>{t(placementKeys.unconnected, "Placement not connected")}</Note>}
      {placement.status === "error" && <Note tone="error">{placement.message}</Note>}
      {studied.status === "error" && <Note tone="error">{studied.message}</Note>}
      <div className={LAYOUT[PANEL.mapPanel]}>
        <div className="flex flex-col">
          {ok && studied.status === "ok" && (
            <>
              <Section title={t(placementKeys.study, "Study")}>
                <Resolve view={view} studied={studied}>
                  {(picked) => (
                    <>
                      <StudyPicker view={view} studied={studied} countries={ok.countries} picked={picked} />
                      <AreaPicker view={view} studied={studied} country={picked?.country ?? null} />
                      {refused !== null && ("refused" in refused ? <Note tone="warn">{REFUSAL[refused.refused](t)}</Note> : <Note tone="error">{refused.failed}</Note>)}
                      {studied.area === null && view.area !== "" && <Note tone="warn">{t(placementKeys.pickArea, "Pick an area, or draw one: a study is bought and kept per area")}</Note>}
                      {picked !== null && studied.area !== null && data !== null && refused === null && picked.published === null && api.mayCall("post", "/library/studies", me.permissions) && <PublishStudy picked={picked} area={studied.area} />}
                    </>
                  )}
                </Resolve>
              </Section>
              {data !== null && <Heat view={view} data={data} legend={legend} />}
            </>
          )}
        </div>
        <div className="flex flex-col">
          {ok && (
            <Section title={t(placementKeys.overlays, "Overlays")}>
              <Row
                icon={Waves}
                label={t(placementKeys.pressure, "Competitor pressure")}
                warn={untraded ?? (view.pressure && legend?.pressure?.levels === null ? t(placementKeys.noPressure, "nothing in view under pressure") : undefined)}
                on={view.pressure}
                onToggle={() => setMapView({ pressure: !view.pressure })}
              />
              <Row
                icon={Store}
                label={t(placementKeys.competitors, "Competitors")}
                warn={untraded ?? (view.competitors && legend?.competitors?.in_view === 0 ? t(placementKeys.noneInView, "none in view") : undefined)}
                on={view.competitors}
                onToggle={() => setMapView({ competitors: !view.competitors })}
              />
              {data?.trade != null && <Tiers shown={tiersShown(view, data)} trade={data.trade} />}
              <Row
                icon={Grid3x3}
                label={t(placementKeys.grid, "Sampling grid")}
                warn={data === null ? untraded ?? undefined : view.grid && ok.reach === null ? t(placementKeys.grid.depth, "pick a depth under Data") : undefined}
                on={view.grid}
                onToggle={() => setMapView({ grid: !view.grid })}
              />
              {view.grid && legend?.grid != null && <GridLegend grid={legend.grid} />}
              <Row icon={MapPin} label={t(hotbar.places, "Google's places")} on={places} onToggle={() => showPlaces(!places)} />
              <Row
                icon={SquareDashed}
                label={t(placementKeys.coverage, "Coverage")}
                on={coverage}
                onToggle={() => (coverage ? closeWindow({ kind: "coverage", calendar: null, edit: null }) : openWindow({ kind: "coverage", calendar: null, edit: null }))}
              />
            </Section>
          )}
          {ok && data !== null && studied.status === "ok" && (
            <Resolve view={view} studied={studied}>
              {(picked) => <DataSection view={view} data={data} ages={legend?.ages ?? null} placement={ok} drawn={studied.drawn} picked={picked?.version ?? null} />}
            </Resolve>
          )}
          {ok && data === null && ok.notice !== null && <Note tone="warn">{ok.notice.text}</Note>}
          <Section title={t(placementKeys.base, "Base")}>
            <ToggleGroup type="single" size="sm" value={base} onValueChange={(v) => typeof v === "string" && v !== "" && setBase(v as Base)} className="px-2">
              <ToggleGroupItem value="schematic">{t(placementKeys.base.schematic, "Schematic")}</ToggleGroupItem>
              <ToggleGroupItem value="satellite">{t(placementKeys.base.satellite, "Satellite")}</ToggleGroupItem>
            </ToggleGroup>
          </Section>
        </div>
      </div>
    </div>
  );
}

/** What `?study` picks, read: its version, the trade and country of it, the caller's category there, and the published study it is of. */
type Picked = { trade: GoogleCategory; country: Country; version: CategoryVersion; head: Category | null; published: PublishedStudy | null };

/** `?study` read for what draws on it; `null` while none is picked or it is not read yet. */
export function Resolve({ view, studied, children }: { view: MapView; studied: Extract<Studied, { status: "ok" }>; children: (p: Picked | null) => ReactNode }) {
  const { study } = view;
  if (study === null) return children(null);
  if (study.kind === "head") {
    const head = studied.head!;
    return children({ trade: head.trade, country: head.country, version: head.head, head, published: null });
  }
  if (study.kind === "version") return <OfVersion id={study.id} published={null}>{children}</OfVersion>;
  return <OfPublished sha={study.sha} area={view.area}>{children}</OfPublished>;
}

function OfVersion({ id, published, children }: { id: number; published: PublishedStudy | null; children: (p: Picked | null) => ReactNode }) {
  const read = useResource(api, "/category-versions/{id}", { params: { path: { id } } });
  const categories = useCategories();
  if (read.status !== "ok" || categories.status !== "ok") return children(null);
  const v = read.data;
  return children({ trade: v.trade, country: v.country, version: v, head: categories.data.find((c) => c.trade.id === v.trade.id && c.country === v.country) ?? null, published });
}

/** A published study, among those the caller may see; the map moved onto its own area. */
function OfPublished({ sha, area, children }: { sha: string; area: string | null; children: (p: Picked | null) => ReactNode }) {
  const read = useResource(api, "/library/studies");
  const study = read.status === "ok" ? read.data.studies.find((s) => s.sha === sha) : undefined;
  useEffect(() => {
    if (study !== undefined && study.area !== area) setMapView({ area: study.area });
  }, [study, area]);
  if (read.status === "ok" && study === undefined) throw new Error(`?study=s${sha}: no published study the caller may see`);
  if (study === undefined) return children(null);
  return <OfVersion id={study.release.version} published={study}>{children}</OfVersion>;
}

type Option = { key: string; label: string; group: "scope" | "category" };

/** A category version to study: the caller's heads (those in the outline's scope first), the picked one's history, the library's versions of its trade, and the studies published of it here; none: the area's grid alone. */
function StudyPicker({ view, studied, countries, picked }: { view: MapView; studied: Extract<Studied, { status: "ok" }>; countries: readonly string[]; picked: Picked | null }) {
  const t = useT();
  const locale = useLocale();
  const categories = useCategories();
  const { categories: scope } = useScope();
  const options: Option[] = (categories.status === "ok" ? categories.data : []).flatMap((c) =>
    studiable(c, countries) ? [{ key: studyText({ kind: "head", trade: c.trade.id, country: c.country }), label: categoryName(c.trade, c.country, locale), group: scope !== null && scope.some((p) => covers(p, c.trade.id, c.country)) ? ("scope" as const) : ("category" as const) }] : [],
  );
  const value = view.study === null ? "" : studyText(view.study);
  const name = picked === null ? null : categoryName(picked.trade, picked.country, locale);
  return (
    <label className="flex h-(--control-h-sm) items-center gap-2 px-2">
      <span className="flex shrink-0 items-center gap-1.5 text-ink-mid">
        {t(placementKeys.trade, "Trade")}
        {view.from !== null && <span className="rounded bg-hover px-1 text-caption text-ink-soft">{FROM_NAME[view.from](t)}</span>}
      </span>
      <NativeSelect
        size="sm"
        wrapperClassName="min-w-0 flex-1"
        value={value}
        onChange={(e) => {
          const study = e.currentTarget.value === "" ? null : parseStudy(e.currentTarget.value);
          setMapView({ study, ...(study !== null && view.heat === null && { heat: "demand" }) });
        }}
      >
        <NativeSelectOption value="">{t(placementKeys.gridOnly, "none · the grid alone")}</NativeSelectOption>
        {value !== "" && !options.some((o) => o.key === value) && <NativeSelectOption value={value}>{picked === null ? "…" : picked.published !== null ? picked.published.title : `${name} · v${picked.version.id}`}</NativeSelectOption>}
        {(["scope", "category"] as const).map((group) => {
          const shown = options.filter((o) => o.group === group);
          return (
            shown.length > 0 && (
              <NativeSelectGroup key={group} label={STUDIES_NAME[group](t)}>
                {shown.map((o) => (
                  <NativeSelectOption key={o.key} value={o.key}>
                    {o.label}
                  </NativeSelectOption>
                ))}
              </NativeSelectGroup>
            )
          );
        })}
        {picked?.head != null && <HistoryOptions category={picked.head} label={t(placementKeys.studies.history, "{category}: your history", { category: name! })} />}
        {picked !== null && <LibraryOptions trade={picked.trade} country={picked.country} label={t(placementKeys.studies.library, "{category}: the library", { category: name! })} />}
        {picked !== null && studied.area !== null && <PublishedOptions trade={picked.trade} country={picked.country} area={studied.area} label={t(placementKeys.studies.published, "Published here")} />}
      </NativeSelect>
      <CategoryButton picked={picked === null ? null : { trade: picked.trade.id, country: picked.country, label: name! }} />
    </label>
  );
}

/** The versions its head moved through, the head aside. */
function HistoryOptions({ category, label }: { category: Category; label: string }) {
  const locale = useLocale();
  const read = useResource(api, "/categories/{trade}/{country}/history", { params: { path: { trade: category.trade.id, country: category.country } } });
  if (read.status !== "ok") return null;
  const seen = new Map<number, string>();
  for (const m of read.data.moves.toSorted((a, b) => b.at.localeCompare(a.at))) if (m.to !== category.head.id && !seen.has(m.to)) seen.set(m.to, m.at);
  if (seen.size === 0) return null;
  return (
    <NativeSelectGroup label={label}>
      {[...seen].map(([id, at]) => (
        <NativeSelectOption key={id} value={studyText({ kind: "version", id })}>
          v{id} · {formatDateTime(at, locale)}
        </NativeSelectOption>
      ))}
    </NativeSelectGroup>
  );
}

/** Each listing of the trade there, at its latest version. */
function LibraryOptions({ trade, country, label }: { trade: GoogleCategory; country: Country; label: string }) {
  const read = useResource(api, "/library", { params: { query: { trade: trade.id, country, sort: "rank" } } });
  if (read.status !== "ok" || read.data.listings.length === 0) return null;
  return (
    <NativeSelectGroup label={label}>
      {read.data.listings.map((l) => (
        <NativeSelectOption key={l.id} value={studyText({ kind: "version", id: l.latest.version })}>
          {l.title} v{l.latest.n} · {l.author}
        </NativeSelectOption>
      ))}
    </NativeSelectGroup>
  );
}

/** The studies published of the trade over this area, each named by the release it was studied under. */
function PublishedOptions({ trade, country, area, label }: { trade: GoogleCategory; country: Country; area: Area; label: string }) {
  const read = useResource(api, "/library/studies", { params: { query: { trade: trade.id, country, area: area.slug } } });
  if (read.status !== "ok" || read.data.studies.length === 0) return null;
  return (
    <NativeSelectGroup label={label}>
      {read.data.studies.map((s) => (
        <NativeSelectOption key={s.sha} value={studyText({ kind: "published", sha: s.sha })}>
          {s.title} · {s.listing_title} v{s.release.n} · {s.author}
        </NativeSelectOption>
      ))}
    </NativeSelectGroup>
  );
}

/** Where a study is defined: the picked category, else every category. */
function CategoryButton({ picked }: { picked: { trade: string; country: Country; label: string } | null }) {
  const t = useT();
  const label = picked === null ? t(placementKeys.categories, "Categories: each defines its studies") : t(placementKeys.category, "{category}: its definition", { category: picked.label });
  return (
    <Button variant="ghost" size="sm" icon aria-label={label} title={label} onClick={() => openWindow(picked === null ? { kind: "categories" } : { kind: "trade", trade: picked.trade, country: picked.country })}>
      <Settings2 aria-hidden />
    </Button>
  );
}

/** The areas a study can be drawn over: the picked category's country's, every one with no category; or a new one drawn. */
function AreaPicker({ view, studied, country }: { view: MapView; studied: Extract<Studied, { status: "ok" }>; country: Country | null }) {
  const t = useT();
  const areas = studied.areas.filter((a) => country === null || a.country === country || a.slug === view.area).toSorted((a, b) => a.name.localeCompare(b.name));
  return (
    <label className="flex h-(--control-h-sm) items-center gap-2 px-2">
      <span className="shrink-0 text-ink-mid">{t(placementKeys.area, "Area")}</span>
      <NativeSelect size="sm" wrapperClassName="min-w-0 flex-1" value={view.area === null || view.area === "" ? "-" : view.area} onChange={(e) => setMapView({ area: e.currentTarget.value === "-" ? null : e.currentTarget.value })}>
        <NativeSelectOption value="-">{view.area === "" ? t(placementKeys.drawing, "drawing one…") : t(placementKeys.pickAreaShort, "pick an area")}</NativeSelectOption>
        {areas.map((a) => (
          <NativeSelectOption key={a.slug} value={a.slug}>
            {a.name} · {a.country}
          </NativeSelectOption>
        ))}
      </NativeSelect>
      <Button variant="ghost" size="sm" icon aria-label={t(placementKeys.drawArea, "Draw a new area")} title={t(placementKeys.drawArea, "Draw a new area")} aria-pressed={view.area === ""} onClick={() => setMapView({ area: "" })}>
        <SquareDashed aria-hidden />
      </Button>
    </label>
  );
}

/** The study drawn published, its category version released in the same step when no listing has it yet. */
function PublishStudy({ picked, area }: { picked: Picked; area: Area }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  return (
    <div className="px-2 py-1">
      <Button size="sm" variant="ghost" className="w-full justify-start" onClick={() => setOpen(true)}>
        <Upload aria-hidden />
        {t(placementKeys.publish.open, "Publish this study…")}
      </Button>
      {open && <PublishStudyDialog picked={picked} area={area} onClose={() => setOpen(false)} />}
    </div>
  );
}

function PublishStudyDialog({ picked, area, onClose }: { picked: Picked; area: Area; onClose: () => void }) {
  const t = useT();
  const locale = useLocale();
  const id = useId();
  const lineage = picked.head?.head.id === picked.version.id ? picked.head.lineage : null;
  const [title, setTitle] = useState(`${googleName(picked.trade, locale)} · ${area.name}`);
  // a head off a listing, unedited, is that listing's release; anything else is found out by asking
  const [releasing, setReleasing] = useState(picked.head?.head.id === picked.version.id && (lineage === null || lineage.edited));
  const [busy, setBusy] = useState(false);
  const { fields, release } = useRelease({ trade: picked.trade, country: picked.country, body: picked.version, lineage, fork: null, title: categoryName(picked.trade, picked.country, locale) });
  const named = title.trim() !== "" && title.trim().length <= 100;
  const submit = async () => {
    setBusy(true);
    try {
      const published = await ok(api.POST("/library/studies", { body: { area: area.slug, version: picked.version.id, title: title.trim(), ...(releasing && release !== null && { release }) } }));
      onClose();
      setMapView({ study: { kind: "published", sha: published.sha } });
    } catch (e) {
      if (e instanceof Refused && e.failure.code === "unreleased_category") setReleasing(true);
      else notifyFailure(e, t);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>{t(placementKeys.publish.title, "Publish this study")}</DialogTitle>
          <DialogDescription>{t(placementKeys.publish.what, "{area} under {category} v{version}: anyone may load it, each load paid by whoever pulls it.", { area: area.name, category: categoryName(picked.trade, picked.country, locale), version: picked.version.id })}</DialogDescription>
        </DialogHeader>
        <Field className="flex flex-col gap-1">
          <FieldLabel htmlFor={`${id}-title`}>{t(placementKeys.publish.name, "The study's title")}</FieldLabel>
          <Input id={`${id}-title`} maxLength={100} value={title} onChange={(e) => setTitle(e.target.value)} />
        </Field>
        {releasing ? (
          <section className="flex flex-col gap-2">
            <p className="text-sm text-ink">{t(placementKeys.publish.release, "Its category version is no listing's yet: it is released in the same step.")}</p>
            {fields}
          </section>
        ) : (
          <p className="text-xs text-ink-soft">{t(placementKeys.publish.public, "A published study is readable by everyone, for good.")}</p>
        )}
        <DialogFooter>
          <Button disabled={busy || !named || (releasing && release === null)} onClick={() => void submit()}>
            {t(placementKeys.publish, "Publish")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Heat({ view, data, legend }: { view: MapView; data: Data; legend: Legend | null }) {
  const t = useT();
  const [more, setMore] = useState(false);
  const trade = data.layers.filter((l) => l.trade);
  const location = data.layers.filter((l) => !l.trade);
  const featured = [...trade.slice(0, FEATURED.trade), ...location.slice(0, FEATURED.location)];
  const rest = [...trade.slice(FEATURED.trade), ...location.slice(FEATURED.location)];
  const row = (l: Layer) => {
    const on = view.heat === l.id;
    return (
      <Row
        key={l.id}
        icon={ICONS[l.id] ?? Grid3x3}
        label={l.name}
        warn={on && legend?.heat?.cells === 0 ? t(placementKeys.noCells, "no cell of the area in view") : undefined}
        on={on}
        onToggle={() => setMapView({ heat: on ? null : l.id })}
      />
    );
  };
  return (
    <Section title={t(placementKeys.heat, "Heat")}>
      {featured.map(row)}
      {rest.length > 0 && (
        <button type="button" onClick={() => setMore(!more)} className="flex h-(--control-h-sm) items-center gap-2 rounded-control px-2 text-ink-soft hover:bg-hover hover:text-ink">
          <ChevronRight className={cn("size-4 transition-transform", more && "rotate-90")} />
          {t(placementKeys.more, "More")}
        </button>
      )}
      {more && rest.map(row)}
      {legend?.heat && <p className="px-2 pt-1 text-caption text-ink-soft">{legend.heat.note}</p>}
    </Section>
  );
}

type TradeData = NonNullable<Data["trade"]>;

/** Each tier of competitor, its marks shown or not; `shown` `null`: every one. */
function Tiers({ shown, trade }: { shown: readonly string[] | null; trade: TradeData }) {
  const t = useT();
  const all = trade.tiers.map((x) => x.name);
  const toggle = (name: string) => {
    const next = all.filter((x) => (shown?.includes(x) ?? true) !== (x === name));
    setMapView({ tiers: next.length === all.length ? null : next });
  };
  return (
    <div className="flex flex-col pl-6">
      {trade.tiers.map((tier) => {
        const on = shown?.includes(tier.name) ?? true;
        const Shown = on ? Eye : EyeOff;
        return (
          <div key={tier.name} className="flex items-center gap-2 px-2 py-0.5">
            <IconButton size="sm" aria-pressed={on} aria-label={t(placementKeys.tier.show, "Show {tier}", { tier: tier.name })} onClick={() => toggle(tier.name)}>
              <Shown />
            </IconButton>
            <span className={cn("min-w-0 flex-1 truncate", !on && "text-ink-soft")}>
              {tier.name} <Count count={tier.fetched_s.length} />
            </span>
          </div>
        );
      })}
    </div>
  );
}

/** As each Via names itself. */
const VIA_NAME: Record<Via, string> = { places: "Google Places", data_for_seo: "DataForSEO" };

/** A pull at a reach and of a Via the person picks: of what the study lacks, or a refresh of what is held older than a stop; each quoted before it is pressed, told as it runs. */
function Pull({ placement: p, drawn }: { placement: Extract<Placement, { status: "ok" }>; drawn: Query }) {
  const t = useT();
  const [precision, setPrecision] = useState(p.reach?.precision ?? 0);
  const [via, setVia] = useState<Via | null>(p.vias.length === 1 ? p.vias[0]! : null);
  const depthId = useId();
  const precisionId = useId();
  const viaId = useId();
  const olderId = useId();
  const reach = p.reach;
  const picked = (depth: number | null, precision: number) => setReach(depth === null ? null : { depth, precision });
  return (
    <div className="flex flex-col gap-1 px-2 py-1">
      <div className="flex items-center gap-2">
        <label htmlFor={viaId} className="shrink-0 text-ink-mid" title={t(placementKeys.pull.via.what, "who answers this pull's listings")}>
          {t(placementKeys.pull.via, "From")}
        </label>
        <NativeSelect id={viaId} size="sm" value={via ?? ""} onChange={(e) => setVia(e.target.value === "" ? null : (e.target.value as Via))}>
          <NativeSelectOption value="">—</NativeSelectOption>
          {p.vias.map((v) => (
            <NativeSelectOption key={v} value={v}>
              {VIA_NAME[v]}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </div>
      <div className="flex items-center gap-2">
        <label htmlFor={depthId} className="shrink-0 text-ink-mid" title={t(placementKeys.pull.depth.what, "places each listing is read to; a Via bills what it reads, whatever it holds")}>
          {t(placementKeys.pull.depth, "Depth")}
        </label>
        <NativeSelect id={depthId} size="sm" value={reach === null ? "" : String(reach.depth)} onChange={(e) => picked(e.target.value === "" ? null : Number(e.target.value), precision)}>
          <NativeSelectOption value="">—</NativeSelectOption>
          {p.depths.map((d) => (
            <NativeSelectOption key={d} value={String(d)}>
              {d}
            </NativeSelectOption>
          ))}
        </NativeSelect>
        <label htmlFor={precisionId} className="shrink-0 text-ink-mid" title={t(placementKeys.pull.precision.what, "the grid's step halved or doubled; finer is asked only where a listing was cut short")}>
          {t(placementKeys.pull.precision, "Step")}
        </label>
        <NativeSelect
          id={precisionId}
          size="sm"
          value={String(precision)}
          onChange={(e) => {
            setPrecision(Number(e.target.value));
            picked(reach?.depth ?? null, Number(e.target.value));
          }}
        >
          {p.precisions.map((x) => (
            <NativeSelectOption key={x} value={String(x)}>
              {x >= 0 ? `÷${2 ** x}` : `×${2 ** -x}`}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </div>
      {reach === null || via === null ? (
        <Button size="sm" variant="secondary" className="w-full" disabled>
          {t(placementKeys.pull.pick, "Pull · pick who answers and how deep")}
        </Button>
      ) : (
        <Quoted drawn={drawn} reach={reach} via={via} older={null} pulling={p.pulling} />
      )}
      <div className="flex items-center gap-2">
        <label htmlFor={olderId} className="shrink-0 text-ink-mid" title={t(placementKeys.pull.older.what, "what is held older than this is asked again, with what is lacking")}>
          {t(placementKeys.pull.older, "Refresh older than")}
        </label>
        <NativeSelect id={olderId} size="sm" value={p.older === null ? "" : String(p.older)} onChange={(e) => setOlder(e.target.value === "" ? null : Number(e.target.value))}>
          <NativeSelectOption value="">—</NativeSelectOption>
          {p.olders.map((o) => (
            <NativeSelectOption key={o.secs} value={String(o.secs)}>
              {o.label}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </div>
      {reach !== null && via !== null && p.older !== null && <Quoted drawn={drawn} reach={reach} via={via} older={p.older} pulling={p.pulling} />}
      {p.progress !== null && <Pulling left={p.progress} />}
    </div>
  );
}

function Quoted({ drawn, reach, via, older, pulling }: { drawn: Query; reach: Reach; via: Via; older: number | null; pulling: boolean }) {
  return "sha" in drawn ? <PublishedQuote sha={drawn.sha} reach={reach} via={via} older={older} pulling={pulling} /> : <StudyQuote q={drawn} reach={reach} via={via} older={older} pulling={pulling} />;
}

function StudyQuote({ q, reach, via, older, pulling }: { q: Extract<Query, { area: string }>; reach: Reach; via: Via; older: number | null; pulling: boolean }) {
  const quote = useResource(api, "/placement/study/quote", { params: { query: { ...q, ...reach, ...(older !== null && { older }) } } });
  return <PullButton quote={quote} drawn={q} reach={reach} via={via} older={older} pulling={pulling} />;
}

function PublishedQuote({ sha, reach, via, older, pulling }: { sha: string; reach: Reach; via: Via; older: number | null; pulling: boolean }) {
  const quote = useResource(api, "/placement/studies/{sha}/quote", { params: { path: { sha }, query: { ...reach, ...(older !== null && { older }) } } });
  return <PullButton quote={quote} drawn={{ sha }} reach={reach} via={via} older={older} pulling={pulling} />;
}

function PullButton({ quote, drawn, reach, via, older, pulling }: { quote: Resource<PullQuote, unknown> & { reload: () => void }; drawn: Query; reach: Reach; via: Via; older: number | null; pulling: boolean }) {
  const t = useT();
  const held = useTokens();
  const spend = useSpendConfirm();
  const verb = older === null ? t(placementKeys.pull.lacking, "Pull what is lacking") : t(placementKeys.pull.refresh, "Refresh");
  if (quote.status !== "ok" || held.status !== "ok") {
    return (
      <Button size="sm" variant="secondary" className="w-full" disabled>
        {verb} · {t(placementKeys.pull.pricing, "pricing …")}
      </Button>
    );
  }
  const priced = quote.data.vias.find((p) => p.via === via);
  if (priced === undefined) throw new Error(`placement: ${via} offered and not quoted`);
  if (priced.units === null) return <Note tone="warn">{priced.refused}</Note>;
  const units = priced.units;
  const most = units.at_most * priced.price;
  if (units.first === 0) {
    return (
      <Button size="sm" variant="secondary" className="w-full" disabled>
        {older === null ? t(placementKeys.pull.whole, "Nothing is lacking at this reach") : t(placementKeys.pull.fresh, "Nothing held is that old")}
      </Button>
    );
  }
  return (
    <>
      <Button
        size="sm"
        variant="secondary"
        className="w-full"
        disabled={pulling}
        onClick={() => void spend.ask(most, () => pull(drawn, reach, via, older).then(quote.reload))}
        title={t(placementKeys.pull.what, "asks {via} the listings this map lacks at the depth and step picked{again}: up to {units} {unit}", { via: VIA_NAME[via], again: older === null ? "" : t(placementKeys.pull.again, ", and again those held older than picked"), units: units.at_most, unit: priced.unit })}
      >
        {units.expected === null
          ? t(placementKeys.pull.unheld, "{verb} · {first}, up to {most}", { verb, first: usd(units.first * priced.price), most: usd(most) })
          : t(placementKeys.pull.priced, "{verb} · ≈ {expected} · up to {most}", { verb, expected: usd(Math.round(units.expected * priced.price)), most: usd(most) })}
      </Button>
      {held.data.reach < most && <p className="text-caption text-ink-soft">{t(placementKeys.pull.short, "May stop short of the finest step — lower the depth or the step, or pull anyway.")}</p>}
      {spend.dialog}
    </>
  );
}

/** Where a pull under way stands: listings answered of those asked, spent, and what is left at the pace so far. */
function Pulling({ left }: { left: Left }) {
  const t = useT();
  const micros = (x: number) => usd(Math.round(x * 1e6));
  return (
    <p className="text-caption text-ink-mid tabular-nums" role="status">
      {t(placementKeys.pull.progress, "{answered}/{asked} listings · {spent} spent · ≈ {left} to go", { answered: left.answered, asked: left.asked, spent: micros(left.usd), left: micros(left.to_go_usd) })}
      {left.to_go_secs !== null && ` · ${took(left.to_go_secs)}`}
    </p>
  );
}

const took = (secs: number) => (secs < 90 ? `${Math.round(secs)} s` : secs < 90 * 60 ? `${Math.round(secs / 60)} min` : `${(secs / 3600).toFixed(1)} h`);

/** The study's ten best sites, numbered on the map; a row or a pin opens a draft there. */
function Sites({ sweep: swept }: { sweep: Sweep | null }) {
  const t = useT();
  if (swept === null) {
    return (
      <Button size="sm" variant="secondary" className="mx-2 my-1" onClick={() => void sweep()}>
        <Crosshair />
        {t(placementKeys.sites, "Top 10 sites")}
      </Button>
    );
  }
  return (
    <>
      <div className="flex items-center gap-2 px-2 pt-1">
        <span className="flex-1 font-medium text-ink">{swept.report.title}</span>
        <IconButton size="sm" variant="ghost" aria-label={t(placementKeys.sites.clear, "Clear the sites")} onClick={() => void clearSweep()}>
          <X />
        </IconButton>
      </div>
      {swept.report.rows.map((r, i) => (
        <button
          key={r.label}
          type="button"
          onClick={() => draftAt({ lat: swept.picks[i]!.lat, lng: swept.picks[i]!.lng })}
          className="flex h-(--control-h-sm) items-center gap-2 rounded-control px-2 text-left text-ink-mid hover:bg-hover hover:text-ink"
        >
          <span className="flex-1 truncate">{r.label}</span>
          <span className="tabular-nums text-ink-soft">{r.value}</span>
        </button>
      ))}
      <p className="px-2 pb-1 text-caption text-ink-soft">{swept.report.note}</p>
    </>
  );
}

/** The sampling lattice drawn: its tiles, and of those a pull starts from, how many are held whole, in part, and not. */
function GridLegend({ grid }: { grid: NonNullable<Legend["grid"]> }) {
  const t = useT();
  const held = [t(placementKeys.grid.whole, "held whole"), t(placementKeys.grid.part, "held in part"), t(placementKeys.grid.none, "not held")];
  return (
    <div className="flex flex-col pb-1 pl-8 text-caption text-ink-mid">
      <span>{t(placementKeys.grid.tiles, "{n} tiles, {m} m apart", { n: grid.tiles, m: Math.round(grid.step_m) })}</span>
      {grid.reuse?.map((n, i) => (
        <span key={i} className="flex items-center gap-2">
          <span className="size-2.5 shrink-0 rounded-full" style={{ background: grid.colors[i] }} />
          <span className="tabular-nums">{n}</span> {held[i]}
        </span>
      ))}
    </div>
  );
}

function DataSection({ view, data, ages, placement, drawn, picked }: { view: MapView; data: Data; ages: Ages | null; placement: Extract<Placement, { status: "ok" }>; drawn: Query | null; picked: CategoryVersion | null }) {
  const t = useT();
  const me = useMe();
  const trade = data.trade;
  const { notice, pullFailed, pullUnfunded, pullShort } = placement;
  const shown = tiersShown(view, data);
  return (
    <Section title={t(placementKeys.data, "Data")}>
      {notice !== null && <Note tone="warn">{notice.text}</Note>}
      {ages !== null && (
        <Fold title={t(placementKeys.age, "Data age · oldest {days} d", { days: Math.round(ages.oldest_days) })}>
          <AgeChart ages={ages} />
        </Fold>
      )}
      {/* a sweep never bought has no trade yet: what it lacks is the notice's */}
      {drawn !== null && (trade !== null || notice?.missing != null) && api.mayCall("post", "sha" in drawn ? "/placement/studies/{sha}/pull" : "/placement/study/pull", me.permissions) && <Pull placement={placement} drawn={drawn} />}
      {pullFailed !== null && <Note tone="error">{pullFailed}</Note>}
      {pullUnfunded && <FundOffer />}
      {pullShort !== null && <Note tone="warn">{t(placementKeys.pull.stopped, "The pull stopped short of its reach at what you can spend: {n} listings of its last round were not bought.", { n: pullShort })}</Note>}
      {trade !== null && data.layers.some((l) => l.id === "demand") && <Sites sweep={placement.sweep} />}
      {trade !== null && trade.categories.length > 0 && (
        <Fold title={t(placementKeys.googleCategories, "Google categories")} open>
          {trade.categories.map((c) => {
            const n = c.counts.filter((_, i) => shown?.includes(trade.tiers[i]!.name) ?? true).reduce((a, b) => a + b, 0);
            return (
              n > 0 && (
                <span key={c.kind} className="flex items-center gap-2 px-2 py-0.5">
                  <span className="size-2.5 shrink-0 rounded-full" style={{ background: c.color }} />
                  <span className="flex-1 truncate">{c.label}</span>
                  <span className="tabular-nums text-ink-soft">{n}</span>
                </span>
              )
            );
          })}
        </Fold>
      )}
      {trade !== null && trade.queries.length > 0 && (
        <Fold title={<>{t(placementKeys.queries, "Search queries")}<Count count={trade.queries.length} /></>}>
          {trade.queries.map((q) => (
            <span key={q.text} className="flex items-center gap-2 px-2 py-0.5">
              <span className="flex-1 truncate">{q.text}</span>
              <span className="tabular-nums text-ink-soft">{q.hits}</span>
            </span>
          ))}
        </Fold>
      )}
      {picked !== null && picked.keywords.length > 0 && (
        <Fold title={t(placementKeys.keywords, "Keywords · weight")}>
          {picked.keywords.map((k) =>
            k.weight === null ? (
              <span key={k.text} className="flex items-center gap-2 px-2 py-0.5 text-accent-warn" title={t(placementKeys.unweighted, "Scanned, not scored: no weight")}>
                <TriangleAlert className="size-3.5 shrink-0" />
                <span className="truncate">{k.text}</span>
              </span>
            ) : (
              <span key={k.text} className="flex items-center gap-2 px-2 py-0.5">
                <span className="w-28 shrink-0 truncate">{k.text}</span>
                <span className="h-1.5 rounded-full bg-ink-soft" style={{ width: `${k.weight * 3}rem` }} />
                <span className="tabular-nums text-ink-soft">{k.weight.toFixed(2)}</span>
              </span>
            ),
          )}
        </Fold>
      )}
      <button
        type="button"
        aria-pressed={view.hideImputed}
        onClick={() => setMapView({ hideImputed: !view.hideImputed })}
        className="flex h-(--control-h-sm) items-center gap-2 rounded-control px-2 text-left text-ink-mid hover:bg-hover hover:text-ink"
      >
        {view.hideImputed ? <EyeOff className="size-4 shrink-0" /> : <Eye className="size-4 shrink-0" />}
        <span className="flex-1">{t(placementKeys.imputed, "Imputed cells · {n} of {cells}", { n: data.imputed, cells: data.cells })}</span>
      </button>
      <div className="flex items-center gap-2 px-2 py-1">
        <span className="w-24 shrink-0 text-ink-mid">{t(placementKeys.opacity, "Opacity {pct}%", { pct: Math.round(view.opacity * 100) })}</span>
        <Slider min={0} max={1} step={0.05} value={view.opacity} onValueChange={(v) => setMapView({ opacity: v })} />
      </div>
      <button
        type="button"
        aria-pressed={view.fade}
        onClick={() => setMapView({ fade: !view.fade })}
        className="flex h-(--control-h-sm) items-center gap-2 rounded-control px-2 text-left text-ink-mid hover:bg-hover hover:text-ink"
      >
        {view.fade ? <Eye className="size-4 shrink-0" /> : <EyeOff className="size-4 shrink-0" />}
        <span className="flex-1">{t(placementKeys.fade, "Fade low cells")}</span>
      </button>
    </Section>
  );
}

/** The overlay's age histogram of the competitors shown: a bar greys as it gets older. */
function AgeChart({ ages }: { ages: Ages }) {
  return (
    <div className="relative mx-2 mt-1 mb-4 h-12">
      {ages.bars.map((b) => (
        <div
          key={b.span}
          title={b.span}
          className="absolute bottom-0 flex items-start justify-center text-caption text-background tabular-nums"
          style={{ left: `${b.left}%`, width: `calc(${b.width}% - 1px)`, height: `${b.height}%`, background: `oklch(0.74 ${(0.16 * b.fresh).toFixed(3)} 235)` }}
        >
          {b.count}
        </div>
      ))}
      {ages.ticks.map((tick) => (
        <span key={tick.label} className="absolute -bottom-4 -translate-x-1/2 text-caption text-ink-soft" style={{ left: `${tick.left}%` }}>
          {tick.label}
        </span>
      ))}
    </div>
  );
}

/** One line on the hotbar item: what the map is drawing. */
export function MapPreview() {
  const t = useT();
  const placement = usePlacement();
  const view = useMapView();
  if (placement.status !== "ok") return placement.status === "unconnected" ? t(placementKeys.unconnected, "Placement not connected") : t(placementKeys.title, "Map");
  const heat = placement.data?.layers.find((l) => l.id === view.heat)?.name ?? t(placementKeys.noHeat, "No heat");
  return [heat, placement.data?.name ?? t(placementKeys.noArea, "no area picked"), view.pressure && placement.data?.trade != null && t(placementKeys.pressureOn, "pressure on"), view.overScope && t(placementKeys.overScope, "your pick, not the scope's")].filter(Boolean).join(" · ");
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col px-1 pt-2">
      <p className="px-2 pb-1 text-caption font-medium tracking-wide text-ink-soft uppercase">{title}</p>
      {children}
    </section>
  );
}

function Fold({ title, open: initial = false, children }: { title: ReactNode; open?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(initial);
  return (
    <>
      <button type="button" onClick={() => setOpen(!open)} className="flex h-(--control-h-sm) items-center gap-2 rounded-control px-2 text-ink-mid hover:bg-hover hover:text-ink">
        <ChevronRight className={cn("size-4 transition-transform", open && "rotate-90")} />
        {title}
      </button>
      {open && <div className="flex flex-col pb-1 pl-6">{children}</div>}
    </>
  );
}

/** `warn`: on or off, it draws nothing here, and why. */
function Row({ icon: Icon, label, warn, on, onToggle }: { icon: ComponentType<{ className?: string }>; label: string; warn?: string | undefined; on: boolean; onToggle: () => void }) {
  const Shown = on ? Eye : EyeOff;
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={onToggle}
      title={warn}
      className={cn("flex h-(--control-h-sm) items-center gap-2 rounded-control px-2 text-left text-ink-mid hover:bg-hover hover:text-ink", on && "text-ink", warn !== undefined && "text-accent-warn hover:text-accent-warn")}
    >
      {warn === undefined ? <Icon className="size-4 shrink-0" /> : <TriangleAlert className="size-4 shrink-0" />}
      <span className="flex-1 truncate">{label}</span>
      {warn !== undefined && <span className="max-w-32 truncate text-caption">{warn}</span>}
      <Shown className={cn("size-4 shrink-0", !on && "text-ink-soft")} />
    </button>
  );
}

function Note({ children, tone }: { children: ReactNode; tone?: "warn" | "error" }) {
  return <p className={cn("px-3 py-1.5 text-ink-soft", tone === "warn" && "text-accent-warn", tone === "error" && "text-accent-error")}>{children}</p>;
}
