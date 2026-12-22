"use client";

import { Button, IconButton, Item, ItemActions, ItemContent, ItemGroup, ItemTitle, Skeleton } from "@evinvest/uikit";
import { Plus, Sparkles } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import { normalized, trades as tradesKeys } from "@/entities/gmb";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import { Refused, api, ok } from "@/shared/api";
import type { Country, KeywordIdea, KeywordVolume } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

type Searched = { volume: number | null; competition: number | null };
type Asked = "volumes" | "ideas";

export type Searching = {
  /** By normalized keyword. */
  known: ReadonlyMap<string, Searched>;
  ideas: KeywordIdea[] | null;
  asking: boolean;
  /** Of `texts`, those whose searches are not held. */
  unknown: number;
  price: (what: Asked) => number | undefined;
  ask: ((what: Asked) => void) | null;
  dialog: ReactNode;
};

/**
 * What Google Ads says of `texts` and of what is searched like `seeds` in `country`: what is held read free, the rest
 * asked when pressed at its price. None without a country.
 */
export function useSearched(country: Country | null, texts: readonly string[], seeds: readonly string[]): Searching {
  const t = useT();
  const tokens = useTokens();
  const spend = useSpendConfirm();
  const [known, setKnown] = useState<ReadonlyMap<string, Searched>>(new Map());
  const [ideas, setIdeas] = useState<KeywordIdea[] | null>(null);
  const [asking, setAsking] = useState(false);
  const learn = (vs: readonly KeywordVolume[]) => setKnown((m) => new Map([...m, ...vs.map((v) => [normalized(v.keyword), { volume: v.volume, competition: v.competition }] as const)]));
  /** Asked of Google Ads, or of what is held; resolves what to keep of its answer. */
  const asked = async (what: Asked, at: Country, buy: boolean): Promise<() => void> => {
    if (what === "volumes") {
      const r = await ok(api.POST("/keywords/volumes", { body: { keywords: [...texts], country: at, buy } }));
      return () => learn(r.volumes);
    }
    const r = await ok(api.POST("/keywords/ideas", { body: { keywords: seeds.slice(0, 20), country: at, buy } }));
    return () => {
      learn(r.ideas);
      setIdeas(r.ideas);
    };
  };
  const wanted = (what: Asked) => (what === "volumes" ? texts : seeds).length > 0;
  const key = JSON.stringify([texts.toSorted(), seeds, country]);
  useEffect(() => {
    if (country === null) return;
    let live = true;
    for (const what of ["volumes", "ideas"] as const) {
      if (!wanted(what)) continue;
      asked(what, country, false).then(
        (keep) => live && keep(),
        (e: unknown) => {
          if (!(e instanceof Refused && e.failure.code === "not_found")) notifyFailure(e, t); // not held: asked when pressed
        },
      );
    }
    return () => {
      live = false;
    };
    // the keywords, the seeds and the country are what it reads
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  const price = (what: Asked) => (tokens.status === "ok" ? tokens.data.prices[`keywords.${what}`] : undefined);
  const ask =
    country === null
      ? null
      : (what: Asked) =>
          void spend.ask(price(what), async () => {
            setAsking(true);
            try {
              (await asked(what, country, true))();
            } catch (e) {
              notifyFailure(e, t);
            } finally {
              setAsking(false);
            }
          });
  const unknown = texts.filter((x) => !known.has(normalized(x))).length;
  return { known, ideas: wanted("ideas") ? ideas : null, asking, unknown, price, ask, dialog: spend.dialog };
}

/** How often it is searched a month; nothing while not known. */
export function Volume({ of }: { of: Searched | undefined }) {
  const t = useT();
  const locale = useLocale();
  const compact = new Intl.NumberFormat(locale, { notation: "compact" });
  return <span className="w-14 shrink-0 text-right text-xs text-ink-soft tabular-nums">{of === undefined ? "" : of.volume === null ? "–" : t(tradesKeys.keywords.volume, "{n}/mo", { n: compact.format(of.volume) })}</span>;
}

/** The searches a month of those not held, asked of all at once: one ask is one task, priced alike for 1 keyword or all. */
export function VolumesAsk({ searching: s }: { searching: Searching }) {
  const t = useT();
  const button = useButtonSize();
  if (s.ask === null) return null;
  const ask = s.ask;
  const price = s.price("volumes");
  if (s.unknown === 0) return <span className="text-xs text-ink-soft">{t(tradesKeys.keywords.volumes.held, "every keyword's monthly searches held")}</span>;
  return (
    <Button variant="outline" size={button("xs")} disabled={s.asking || price === undefined} onClick={() => ask("volumes")}>
      {t(tradesKeys.keywords.volumes, "Monthly searches of {count} · {n}", { count: s.unknown, n: price === undefined ? "…" : usd(price) })}
    </Button>
  );
}

/** Keywords searched like the seeds, those among `texts` left out, each with why; `take` adds one, none while it cannot. */
export function Suggested({ searching: s, texts, take }: { searching: Searching; texts: readonly string[]; take: ((idea: KeywordIdea) => void) | null }) {
  const t = useT();
  const button = useButtonSize();
  const price = s.price("ideas");
  const fresh = (s.ideas ?? []).filter((i) => !texts.includes(normalized(i.keyword)));
  return (
    <>
      <span className="flex flex-wrap items-center gap-2 text-sm font-medium text-ink">
        <Sparkles aria-hidden className="size-4" />
        {t(tradesKeys.keywords.suggested, "Suggested keywords")}
        <span className="flex-1" />
        {s.ask !== null && (
          <Button variant="outline" size={button("xs")} disabled={s.asking || price === undefined} onClick={() => s.ask?.("ideas")}>
            {t(tradesKeys.keywords.suggest, "Ask Google Ads · {n}", { n: price === undefined ? "…" : usd(price) })}
          </Button>
        )}
      </span>
      {s.ask === null && <p className="text-xs text-ink-soft">{t(tradesKeys.keywords.nowhere, "No country: Google Ads is read per country.")}</p>}
      {s.asking && <Skeleton className="h-16" />}
      {fresh.length > 0 && (
        <ItemGroup className="divide-y divide-border rounded-panel border border-border">
          {fresh.map((i) => (
            <Item key={i.keyword} size="sm" role="listitem" title={i.why}>
              <ItemContent className="min-w-0">
                <ItemTitle className="w-full truncate">{i.keyword}</ItemTitle>
              </ItemContent>
              <ItemActions>
                {i.competition !== null && <span className="text-xs text-ink-soft tabular-nums">{t(tradesKeys.keywords.competition, "competition {n}", { n: i.competition })}</span>}
                <Volume of={i} />
                <IconButton size="sm" disabled={take === null} aria-label={t(tradesKeys.keywords.take, "Add {keyword}", { keyword: i.keyword })} onClick={() => take?.(i)}>
                  <Plus aria-hidden />
                </IconButton>
              </ItemActions>
            </Item>
          ))}
        </ItemGroup>
      )}
      {s.ideas !== null && fresh.length === 0 && <p className="text-xs text-ink-soft">{t(tradesKeys.keywords.suggested.none, "Every suggestion is among its keywords.")}</p>}
    </>
  );
}
