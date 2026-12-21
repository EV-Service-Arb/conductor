"use client";

import { Button, Skeleton } from "@evinvest/uikit";
import { Sparkles } from "lucide-react";
import { useEffect, useState } from "react";

import { LANG } from "@/entities/gmb";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import { api, ok } from "@/shared/api";
import type { Gmb, KeywordIdea, KeywordVolume } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

import { readOf, scanKeys, useScanRead, kindLabel } from "../model/scan";

/** Where and in what a GBP's keywords are searched; none without a pin or a country. */
function asked(gmb: Gmb) {
  if (gmb.location === null || gmb.country === null) return null;
  return { at: { lat: gmb.location.lat, lng: gmb.location.lng }, language: LANG[gmb.country.code] };
}

/** How often each of `terms` is searched a month in `gmb`'s country, asked when pressed, at its price. */
export function useVolumes(gmb: Gmb, terms: readonly string[]): { volumes: ReadonlyMap<string, number | null> | null; ask: (() => void) | null; price: number | undefined; dialog: React.ReactNode } {
  const t = useT();
  const held = useTokens();
  const spend = useSpendConfirm();
  const [volumes, setVolumes] = useState<{ of: string; v: Map<string, number | null> } | null>(null);
  const where = asked(gmb);
  const key = JSON.stringify(terms);
  const price = held.status === "ok" ? held.data.prices["keywords.volumes"] : undefined;
  const ask =
    where === null || terms.length === 0
      ? null
      : () =>
          void spend.ask(price, async () => {
            try {
              const r = await ok(api.POST("/keywords/volumes", { body: { keywords: [...terms], ...where } }));
              setVolumes({ of: key, v: new Map(r.volumes.map((v: KeywordVolume) => [v.keyword, v.volume])) });
            } catch (e) {
              notifyFailure(e, t);
            }
          });
  return { volumes: volumes?.of === key ? volumes.v : null, ask, price, dialog: spend.dialog };
}

/**
 * Keywords worth tracking for `gmb`: what Google Ads relates to its category's (`seeds`), asked when pressed at its
 * price, and the categories its rivals rank in its latest scan (`scan`), free; each with why, those tracked
 * (`tracked`) left out. `keep` opens where a keyword is added.
 */
export function Suggestions({ gmb, seeds, tracked, scan, keep }: { gmb: Gmb; seeds: readonly string[]; tracked: readonly string[]; scan: number | null; keep: (() => void) | null }) {
  const t = useT();
  const button = useButtonSize();
  const held = useTokens();
  const spend = useSpendConfirm();
  const [ideas, setIdeas] = useState<KeywordIdea[] | null>(null);
  const [asking, setAsking] = useState(false);
  const where = asked(gmb);
  const price = held.status === "ok" ? held.data.prices["keywords.ideas"] : undefined;
  const has = (k: string) => tracked.some((x) => x.toLowerCase() === k.toLowerCase());
  const ask = () =>
    void spend.ask(price, async () => {
      setAsking(true);
      try {
        const r = await ok(api.POST("/keywords/ideas", { body: { keywords: seeds.slice(0, 20), ...where! } }));
        setIdeas(r.ideas);
      } catch (e) {
        notifyFailure(e, t);
      } finally {
        setAsking(false);
      }
    });
  return (
    <section className="flex flex-col gap-2">
      {spend.dialog}
      <h4 className="flex items-center gap-2 text-sm font-medium text-ink">
        <Sparkles aria-hidden className="size-4" />
        {t(scanKeys.suggest, "Suggested keywords")}
        <span className="flex-1" />
        {where !== null && seeds.length > 0 && (
          <Button variant="outline" size={button("xs")} disabled={asking || price === undefined} onClick={ask}>
            {t(scanKeys.suggest.ask, "Ask Google Ads · {n}", { n: price === undefined ? "…" : usd(price) })}
          </Button>
        )}
      </h4>
      {where === null && <p className="text-xs text-ink-soft">{t(scanKeys.suggest.nowhere, "It has no pin or no country: Google Ads is read where it stands.")}</p>}
      {asking && <Skeleton className="h-16" />}
      {ideas !== null && (
        <ul className="flex flex-col divide-y divide-border rounded-lg border border-border text-sm">
          {ideas
            .filter((i) => !has(i.keyword))
            .map((i) => (
              <li key={i.keyword} className="flex items-baseline gap-2 px-3 py-1.5" title={i.why}>
                <span className="min-w-0 flex-1 truncate text-ink">{i.keyword}</span>
                <span className="text-xs tabular-nums text-ink-soft">{i.volume === null ? "–" : t(scanKeys.suggest.volume, "{n}/mo", { n: i.volume })}</span>
                {keep !== null && (
                  <Button variant="ghost" size={button("xs")} onClick={keep}>
                    {t(scanKeys.suggest.keep, "Add…")}
                  </Button>
                )}
              </li>
            ))}
        </ul>
      )}
      {scan !== null && <RivalCategories scan={scan} has={has} keep={keep} />}
    </section>
  );
}

/** The categories its rivals hold in the top 3 of its latest scan, most first: free, from what the scan holds. */
function RivalCategories({ scan, has, keep }: { scan: number; has: (k: string) => boolean; keep: (() => void) | null }) {
  const t = useT();
  const button = useButtonSize();
  const read = useScanRead(scan);
  const [counted, setCounted] = useState<[string, number][] | null>(null);
  const data = read.status === "ok" ? read.data : null;
  useEffect(() => {
    if (data === null) return;
    let live = true;
    void readOf(data.read).then((code) => {
      if (!live) return;
      const rivals = code.rivals(Uint32Array.from(data.read.setup.terms.map((_, i) => i))) as [string, { solv: number | null }][];
      const category = new Map(data.read.places.map((p) => [p.id, kindLabel(p)]));
      const n = new Map<string, number>();
      for (const [id, f] of rivals) {
        const c = category.get(id);
        if (c != null && (f.solv ?? 0) > 0) n.set(c, (n.get(c) ?? 0) + 1);
      }
      setCounted([...n].toSorted((a, b) => b[1] - a[1]).slice(0, 8));
    });
    return () => {
      live = false;
    };
    // the scan's id and its cells name what it reads
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data?.scan.id, data?.scan.cells]);
  const shown = (counted ?? []).filter(([c]) => !has(c));
  if (shown.length === 0) return null;
  return (
    <ul className="flex flex-col divide-y divide-border rounded-lg border border-dashed border-border text-sm">
      {shown.map(([c, n]) => (
        <li key={c} className="flex items-baseline gap-2 px-3 py-1.5" title={t(scanKeys.suggest.rivals, "The category of {n} rivals in a top 3 of its latest scan", { n })}>
          <span className="min-w-0 flex-1 truncate text-ink">{c.toLowerCase()}</span>
          <span className="text-xs text-ink-soft">{t(scanKeys.suggest.rivalsShort, "{n} rivals' category", { n })}</span>
          {keep !== null && (
            <Button variant="ghost" size={button("xs")} onClick={keep}>
              {t(scanKeys.suggest.keep, "Add…")}
            </Button>
          )}
        </li>
      ))}
    </ul>
  );
}
