"use client";

import { Button, Item, ItemActions, ItemContent, ItemGroup, ItemTitle, cn } from "@evinvest/uikit";
import { ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { useMemo, useState } from "react";

import type { RankScan } from "@/shared/api/schema";

import { type Listed, categoryName, categoryOf, googleName, openWindow, useGmbTags, useTrade, windowKeys } from "@/entities/gmb";
import { Suggested, Volume, VolumesAsk, useSearched } from "@/features/keyword-research";
import { pressureAt, setMapView, usePlacement } from "@/features/placement-overlay";
import { ENGINE_NAME, Launcher, RivalCategories, ScanView, Schedules, SCAN_STATE, scanKeys, setScanParams, useScanParams, useScans } from "@/features/rank-scan";
import { useLocale, useT } from "@/shared/i18n";
import { useButtonSize } from "@/shared/ui/touch";

/** Where it ranks (02b): a scan set up or read, its scans newest first, its category's keywords. */
export function RankingTab({ listed }: { listed: Listed }) {
  const { gmb } = listed;
  const t = useT();
  const button = useButtonSize();
  const { tags } = useGmbTags();
  const locale = useLocale();
  const trade = useTrade(gmb.trade, gmb.country?.code ?? null);
  const placed = tags.categories === null || (gmb.trade !== null && trade === null) ? null : categoryOf(gmb, tags.categories);
  const scans = useScans(gmb.id);
  const params = useScanParams();
  const placement = usePlacement();
  const shownStudy = placement.status === "ok" ? placement.data : null;
  const study = useMemo(() => (shownStudy === null ? null : { shown: shownStudy, pressureAt }), [shownStudy]);
  const [fresh, setFresh] = useState(false);
  const list = scans.status === "ok" ? scans.data.scans : [];
  const shown = fresh ? "new" : (params.scan ?? list[0]?.id ?? "new");
  const setPicked = (id: number | "new") => {
    setFresh(id === "new");
    if (id !== "new") setScanParams({ scan: id, vs: null, pt: null, rival: null });
  };
  const at = typeof shown === "number" ? list.findIndex((s) => s.id === shown) : -1;
  const offered = placed?.status === "set_up" ? placed.category.head.keywords.map((k) => k.text) : [];
  const last = list[0]?.setup ?? null;
  const tracked = placed?.status === "set_up" ? placed.category.head.keywords.map((k) => k.text) : [];
  const searching = useSearched(gmb.country?.code ?? null, tracked, tracked);
  const shownTyped = placed?.status === "set_up" ? typed(list, placed.category.head.keywords) : [];
  const keep = placed?.status === "set_up" ? () => openWindow({ kind: "trade", trade: placed.category.trade.id, country: placed.category.country }) : null;
  return (
    <div className="flex flex-col gap-5 p-5">
      <section className="flex flex-col gap-3">
        <h3 className="flex items-center gap-2 text-sm font-semibold text-ink">
          {shown === "new" ? t(scanKeys.new, "A new scan") : t(scanKeys.one, "Scan of {at}", { at: new Date(list[at]?.started_at ?? "").toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" }) })}
          <span className="ml-auto flex items-center gap-1">
            {typeof shown === "number" && (
              <>
                <Button variant="ghost" size={button("xs")} icon disabled={at >= list.length - 1} aria-label={t(scanKeys.older, "The scan before")} onClick={() => setPicked(list[at + 1]!.id)}>
                  <ChevronLeft aria-hidden />
                </Button>
                <Button variant="ghost" size={button("xs")} icon disabled={at <= 0} aria-label={t(scanKeys.newer, "The scan after")} onClick={() => setPicked(list[at - 1]!.id)}>
                  <ChevronRight aria-hidden />
                </Button>
              </>
            )}
            {shown !== "new" && (
              <Button variant="outline" size={button("xs")} onClick={() => setPicked("new")}>
                <Plus aria-hidden />
                {t(scanKeys.new.short, "New scan")}
              </Button>
            )}
          </span>
        </h3>
        {shown !== "new" && gmb.areas.length > 0 && gmb.trade !== null && gmb.country !== null && study === null && (
          <Button
            variant="ghost"
            size={button("xs")}
            className="self-start"
            onClick={() => setMapView({ study: { kind: "head", trade: gmb.trade!, country: gmb.country!.code }, area: gmb.areas[0]!, pressure: true })}
          >
            {t(scanKeys.study, "Show its area's study: rivals' pressure on the map, and under each quadrant")}
          </Button>
        )}
        {shown === "new" ? <Launcher key={gmb.id} listed={listed} offered={offered} last={last} onStarted={setPicked} /> : <ScanView key={shown} id={shown} gmb={gmb} list={list} study={study} />}
      </section>

      {list.length > 0 && (
        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-semibold text-ink">{t(windowKeys.ranking.history, "Scans")}</h3>
          <ItemGroup className="divide-y divide-border rounded-panel border border-border">
            {list.map((s) => (
              <Item key={s.id} asChild size="sm" className={cn("flex-nowrap text-left hover:bg-hover", s.id === shown && "bg-selected")}>
                <button type="button" aria-pressed={s.id === shown} onClick={() => setPicked(s.id)}>
                  <ItemContent className="min-w-0">
                    <ItemTitle className="w-full truncate">{s.setup.terms.join(", ")}</ItemTitle>
                    <span className="text-xs tabular-nums text-ink-soft">
                      {new Date(s.started_at).toLocaleDateString(locale, { dateStyle: "medium" })} · {s.setup.source.kind === "answers" && `${ENGINE_NAME[s.setup.source.engine.kind]} · `}{s.setup.source.kind === "answers" && "country" in s.setup.source.engine ? s.setup.source.engine.country : s.setup.shape.kind === "square" ? `${s.setup.shape.side}×${s.setup.shape.side}` : `◎${s.setup.shape.rings}`} · {SCAN_STATE[s.state](t)}
                    </span>
                  </ItemContent>
                  <ItemActions className="text-xs tabular-nums text-ink">{headline(s)}</ItemActions>
                </button>
              </Item>
            ))}
          </ItemGroup>
        </section>
      )}

      <Schedules gmb={gmb.id} setup={at >= 0 ? list[at]!.setup : null} via={at >= 0 ? list[at]!.via : null} />

      <section className="flex flex-col gap-2">
        <h3 className="flex items-baseline justify-between text-sm font-semibold text-ink">
          {t(windowKeys.ranking.keywords, "Keywords")}
          {placed?.status === "set_up" && (
            <span className="flex items-center gap-2 text-xs font-normal text-ink-soft">
              {t(windowKeys.ranking.tracked, "{n} tracked", { n: placed.category.head.keywords.length })}
              <Button variant="ghost" size={button("xs")} onClick={() => openWindow({ kind: "scans", at: `cat:${placed.category.trade.id}.${placed.category.country}` })}>
                {t(scanKeys.batch.category, "Scan every GBP of {category}", { category: categoryName(placed.category.trade, placed.category.country, locale) })}
              </Button>
            </span>
          )}
        </h3>
        {placed === null && <p className="text-sm text-ink-soft">{t(windowKeys.ranking.trades.unread, "Its category is not read yet.")}</p>}
        {placed?.status === "no_trade" && <p className="text-sm text-ink-soft">{t(windowKeys.ranking.noTrade, "No trade: its keywords are its category's.")}</p>}
        {placed?.status === "no_country" && <p className="text-sm text-ink-soft">{t(windowKeys.ranking.noCountry, "No country: {trade}'s keywords are per country.", { trade: googleName(trade!, locale) })}</p>}
        {placed?.status === "not_set_up" && (
          <p className="flex flex-wrap items-center gap-2 text-sm text-ink-soft">
            {t(windowKeys.ranking.notSetUp, "{category} is not set up: it has no keywords.", { category: categoryName(trade!, placed.country, locale) })}
            <Button variant="outline" size={button("sm")} onClick={() => openWindow({ kind: "trade", trade: placed.trade, country: placed.country })}>
              {t(windowKeys.ranking.setUp, "Set it up")}
            </Button>
          </p>
        )}
        {placed?.status === "set_up" &&
          (placed.category.head.keywords.length === 0 ? (
            <p className="text-sm text-ink-soft">{t(windowKeys.ranking.none, "{category} tracks no keywords yet.", { category: categoryName(placed.category.trade, placed.category.country, locale) })}</p>
          ) : (
            <ItemGroup className="divide-y divide-border rounded-panel border border-border">
              {placed.category.head.keywords.map((k) => (
                <Item key={k.text} size="sm" role="listitem">
                  <ItemContent>
                    <ItemTitle>{k.text}</ItemTitle>
                  </ItemContent>
                  <ItemActions>
                    <Volume of={searching.known.get(k.text)} />
                    <TermFigures term={k.text} list={list} />
                  </ItemActions>
                </Item>
              ))}
            </ItemGroup>
          ))}
        {placed?.status === "set_up" && shownTyped.length > 0 && (
          <ItemGroup className="divide-y divide-border rounded-panel border border-dashed border-border">
            {shownTyped.map((x) => (
              <Item key={x} size="sm" role="listitem">
                <ItemContent>
                  <ItemTitle>{x}</ItemTitle>
                </ItemContent>
                <ItemActions className="flex-wrap">
                <TermFigures term={x} list={list} />
                <Button variant="outline" size={button("xs")} onClick={() => openWindow({ kind: "trade", trade: placed.category.trade.id, country: placed.category.country })}>
                  {t(scanKeys.keep, "Add to {category}'s keywords…", { category: categoryName(placed.category.trade, placed.category.country, locale) })}
                </Button>
                </ItemActions>
              </Item>
            ))}
          </ItemGroup>
        )}
        {tracked.length > 0 && (
          <span className="self-start">
            <VolumesAsk searching={searching} />
          </span>
        )}
        {searching.dialog}
        <Suggested searching={searching} texts={[...tracked, ...shownTyped]} take={keep} />
        {list[0] !== undefined && <RivalCategories scan={list[0].id} has={(c) => [...tracked, ...shownTyped].some((x) => x.toLowerCase() === c.toLowerCase())} keep={keep} />}
      </section>
    </div>
  );
}

/** ATRP, and ARP with where it was found: ARP alone hides the misses. */
function headline(s: RankScan): string {
  const f = s.figures;
  if (f === null || f.answered === 0) return "–";
  const atrp = f.found === 0 ? `${s.setup.depth}+` : f.atrp!.toFixed(1);
  return `${atrp} · ${f.arp === null ? "–" : f.arp.toFixed(1)} ${f.found}/${f.answered}`;
}

/** Terms its scans asked that its category does not track. */
function typed(list: readonly RankScan[], keywords: readonly { text: string }[]): string[] {
  return [...new Set(list.flatMap((s) => s.setup.terms))].filter((x) => !keywords.some((k) => k.text === x));
}

/** A term's figures in the latest scan that asked it, and the change since the scan of the same setup before it. */
function TermFigures({ term, list }: { term: string; list: readonly RankScan[] }) {
  const t = useT();
  const of = (s: RankScan) => s.by_term[s.setup.terms.indexOf(term)] ?? null;
  const last = list.find((s) => of(s) !== null && of(s)!.answered > 0);
  if (last === undefined) return <span className="text-xs text-ink-soft">{t(scanKeys.unscanned, "not scanned")}</span>;
  const f = of(last)!;
  const before = list.find((s) => s.setup_id === last.setup_id && s.started_at < last.started_at && of(s) !== null);
  const d = before === undefined || f.atrp === null || of(before)!.atrp === null ? null : f.atrp - of(before)!.atrp!;
  return (
    <span className="flex items-baseline gap-2 text-xs tabular-nums text-ink-soft">
      <span className="text-ink">ATRP {f.found === 0 ? `${last.setup.depth}+` : f.atrp!.toFixed(1)}</span>
      {d !== null && Math.abs(d) >= 0.05 && <span className={d < 0 ? "text-positive" : "text-accent-error"}>{`${d > 0 ? "+" : "−"}${Math.abs(d).toFixed(1)}`}</span>}
      <span>{`ARP ${f.arp === null ? "–" : f.arp.toFixed(1)} · ${f.found}/${f.answered}`}</span>
    </span>
  );
}
