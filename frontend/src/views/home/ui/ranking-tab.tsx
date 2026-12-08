"use client";

import { Button, Planned, cn } from "@evinvest/uikit";
import { ChevronLeft, ChevronRight, Plus, Sparkles } from "lucide-react";
import { useState } from "react";

import { type Listed, categoryName, categoryOf, googleName, openWindow, useGmbTags, useTrade, windowKeys } from "@/entities/gmb";
import { Launcher, ScanView, scanKeys, useScans } from "@/features/rank-scan";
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
  const [picked, setPicked] = useState<number | "new" | null>(null);
  const list = scans.status === "ok" ? scans.data.scans : [];
  const shown = picked ?? list[0]?.id ?? "new";
  const at = typeof shown === "number" ? list.findIndex((s) => s.id === shown) : -1;
  const offered = placed?.status === "set_up" ? placed.category.head.keywords.map((k) => k.text) : [];
  const last = list[0]?.setup ?? null;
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
        {shown === "new" ? <Launcher key={gmb.id} listed={listed} offered={offered} last={last} onStarted={setPicked} /> : <ScanView key={shown} id={shown} />}
      </section>

      {list.length > 0 && (
        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-semibold text-ink">{t(windowKeys.ranking.history, "Scans")}</h3>
          <ul className="flex flex-col divide-y divide-border rounded-lg border border-border">
            {list.map((s) => (
              <li key={s.id}>
                <button type="button" onClick={() => setPicked(s.id)} className={cn("flex w-full items-center gap-2 px-3 py-2 text-left text-xs text-ink hover:bg-hover", s.id === shown && "bg-hover")}>
                  <span className="tabular-nums text-ink-soft">{new Date(s.started_at).toLocaleDateString(locale, { dateStyle: "medium" })}</span>
                  <span className="min-w-0 flex-1 truncate">{s.setup.terms.join(", ")}</span>
                  <span className="tabular-nums text-ink-soft">{s.setup.shape.kind === "square" ? `${s.setup.shape.side}×${s.setup.shape.side}` : `◎${s.setup.shape.rings}`}</span>
                  <span className="text-ink-soft">{t(scanKeys.state[s.state], s.state)}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      <section className="flex flex-col gap-2">
        <h3 className="flex items-baseline justify-between text-sm font-semibold text-ink">
          {t(windowKeys.ranking.keywords, "Keywords")}
          {placed?.status === "set_up" && <span className="text-xs font-normal text-ink-soft">{t(windowKeys.ranking.tracked, "{n} tracked", { n: placed.category.head.keywords.length })}</span>}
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
            <ul className="flex flex-col divide-y divide-border rounded-lg border border-border">
              {placed.category.head.keywords.map((k) => (
                <li key={k.text} className="px-3 py-2 text-sm text-ink">
                  {k.text}
                </li>
              ))}
            </ul>
          ))}
        <Planned what={t(windowKeys.ranking.suggested.what, "Keywords worth tracking, from the category's searches and its competitors")}>
          <p className="flex items-center gap-2 text-sm font-medium text-ink">
            <Sparkles aria-hidden className="size-4" />
            {t(windowKeys.ranking.suggested, "Suggested keywords")}
          </p>
        </Planned>
      </section>
    </div>
  );
}
