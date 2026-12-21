"use client";

import { Button, Card, CardContent, Input, toast } from "@evinvest/uikit";
import { type ChangeEvent, useState } from "react";

import { micros, usd } from "@/entities/tokens";
import { api, ok } from "@/shared/api";
import type { Price, PricedItem, Rate, Scope } from "@/shared/api/schema";
import { type T, nav, useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";
import { prices as pricesKeys } from "../model/i18n";

const SCOPE_NAME = {
  conductor: (t) => t(pricesKeys.scope.conductor, "GBPs and the map"),
  review_archive: (t) => t(nav.reviewArchive, "Review Archive"),
  browsers: (t) => t(pricesKeys.scope.browsers, "Antidetect browsers and phones"),
  placement: (t) => t(pricesKeys.scope.placement, "Placement studies"),
} satisfies Record<Scope, (t: T) => string>;

/** "a request", or "per 1,000,000 token" for what is priced by the million. */
const perUnit = (t: T, p: Price) => (p.per === 1 ? t(pricesKeys.per, "a {unit}", { unit: p.unit }) : t(pricesKeys.perMany, "per {n} {unit}", { n: p.per.toLocaleString(), unit: p.unit }));

/** In first-seen order. */
function grouped<K>(prices: Price[], by: (p: Price) => K): [K, Price[]][] {
  const groups = new Map<K, Price[]>();
  for (const p of prices) groups.set(by(p), [...(groups.get(by(p)) ?? []), p]);
  return [...groups];
}

/** A multiplier typed, to three decimals as stored; `undefined` not a number this field takes. */
const thousandths = (raw: string): number | undefined => {
  const n = raw.trim() === "" ? NaN : Number(raw);
  return Number.isFinite(n) && n >= 0 ? Math.round(n * 1e3) / 1e3 : undefined;
};

/** The server's `Rate::price`: the cost × the multiplier, in millionths of a dollar, rounded up. */
const priceOf = (cost: number | undefined, multiplier: number | undefined) => (cost === undefined || multiplier === undefined ? undefined : Math.ceil((cost * Math.round(multiplier * 1e3)) / 1e3));

type Field = "multiplier" | "cost";
const draftKey = (item: PricedItem, field: Field) => `${item}:${field}`;

/**
 * What a token is worth, and every costly action, by where it happens and with what: what its units cost us
 * in dollars and the multiplier a person is charged over it, set in place; only what changed is sent.
 */
export function PricesCard({ prices, rate, onSaved }: { prices: Price[]; rate: Rate; onSaved: () => void }) {
  const t = useT();
  const button = useButtonSize();
  const size = useControlSize();
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const shownMultiplier = (p: Price) => drafts[draftKey(p.item, "multiplier")] ?? p.multiplier.multiplier.toString();
  const shownCost = (p: Price) => drafts[draftKey(p.item, "cost")] ?? String(p.cost.usd_micros / 1e6);
  const multiplierChanged = prices.filter((p) => thousandths(shownMultiplier(p)) !== p.multiplier.multiplier);
  const costChanged = prices.filter((p) => micros(shownCost(p)) !== p.cost.usd_micros);
  const invalid = multiplierChanged.some((p) => thousandths(shownMultiplier(p)) === undefined) || costChanged.some((p) => micros(shownCost(p)) === undefined);
  const changes = multiplierChanged.length + costChanged.length;
  const shownPrice = (p: Price) => {
    const n = priceOf(micros(shownCost(p)), thousandths(shownMultiplier(p)));
    return n === undefined ? "—" : usd(n);
  };

  const save = () => {
    setBusy(true);
    ok(
      api.PUT("/admin/tokens/prices", {
        body: {
          multipliers: Object.fromEntries(multiplierChanged.map((p) => [p.item, thousandths(shownMultiplier(p))])),
          costs: Object.fromEntries(costChanged.map((p) => [p.item, micros(shownCost(p))! / 1e6])),
        },
      }),
    )
      .then(() => {
        toast.positive(t(pricesKeys.saved, "Prices saved"));
        setDrafts({});
        onSaved();
      })
      .catch((err: unknown) => notifyFailure(err, t))
      .finally(() => setBusy(false));
  };
  const edit = (item: PricedItem, field: Field) => (e: ChangeEvent<HTMLInputElement>) => setDrafts((d) => ({ ...d, [draftKey(item, field)]: e.target.value }));

  return (
    <Card className="gap-3 py-4">
      <CardContent className="flex flex-col gap-4 px-4">
        <header className="flex flex-wrap items-baseline gap-2">
          <h2 className="text-sm font-semibold text-ink">{t(pricesKeys.title, "Prices")}</h2>
          <p className="basis-full text-xs text-ink-soft">
            {t(pricesKeys.why, "Cost: what it costs us, in dollars. ×: what a person is charged over it, 1 at cost, 0 for free. Cached answers and a person's own Maps keys cost nothing.")}
          </p>
        </header>
        <TokenRate rate={rate} onSaved={onSaved} />
        {grouped(prices, (p) => p.scope).map(([scope, ofScope]) => (
          <section key={scope} className="flex flex-col gap-3">
            <h3 className="text-xs font-semibold tracking-wide text-ink-soft uppercase">{SCOPE_NAME[scope](t)}</h3>
            {grouped(ofScope, (p) => p.tool_title).map(([tool, items]) => (
              <div key={tool} className="flex flex-col gap-1">
                <h4 className="text-sm text-ink">{tool}</h4>
                <ul className="flex flex-col divide-y divide-border">
                  {items.map((p) => (
                    <li key={p.item} className="flex flex-wrap items-center gap-x-4 gap-y-1 py-2">
                      <div className="flex min-w-0 flex-1 basis-64 flex-col">
                        <span className="text-sm text-ink">{p.title}</span>
                        <span className="text-xs text-ink-soft">{p.description}</span>
                      </div>
                      <label className="flex items-center gap-1.5 text-xs text-ink-soft">
                        <Input
                          type="number"
                          inputMode="decimal"
                          min={0}
                          step="any"
                          size={size}
                          className="w-24 tabular-nums"
                          aria-label={t(pricesKeys.cost.label, "{item}: cost in dollars {per}", { item: p.title, per: perUnit(t, p) })}
                          aria-invalid={micros(shownCost(p)) === undefined || undefined}
                          value={shownCost(p)}
                          onChange={edit(p.item, "cost")}
                        />
                        <span className="w-24">$ {perUnit(t, p)}</span>
                      </label>
                      <label className="flex items-center gap-1.5 text-xs text-ink-soft">
                        <span>×</span>
                        <Input
                          type="number"
                          inputMode="decimal"
                          min={0}
                          step="any"
                          size={size}
                          className="w-20 tabular-nums"
                          aria-label={t(pricesKeys.multiplier.label, "{item}: multiplier", { item: p.title })}
                          aria-invalid={thousandths(shownMultiplier(p)) === undefined || undefined}
                          value={shownMultiplier(p)}
                          onChange={edit(p.item, "multiplier")}
                        />
                      </label>
                      <span className="w-24 text-sm tabular-nums text-ink">
                        {shownPrice(p)}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </section>
        ))}
        <footer className="flex items-center gap-2">
          <Button type="button" size={button("sm")} disabled={busy || invalid || changes === 0} onClick={save}>
            {changes === 0 ? t(pricesKeys.save, "Save") : t(pricesKeys.save.count, "Save {n}", { n: changes })}
          </Button>
          {changes > 0 && (
            <Button type="button" variant="ghost" size={button("sm")} disabled={busy} onClick={() => setDrafts({})}>
              {t(pricesKeys.reset, "Undo changes")}
            </Button>
          )}
        </footer>
      </CardContent>
    </Card>
  );
}

/** What a token is worth, set by itself: a person's tokens are their dollars over it. */
function TokenRate({ rate, onSaved }: { rate: Rate; onSaved: () => void }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const size = useControlSize();
  const [typed, setTyped] = useState(String(rate.usd_micros / 1e6));
  const [busy, setBusy] = useState(false);
  const n = micros(typed);
  const save = () => {
    if (n === undefined) throw new Error("a rate saved that is no amount");
    setBusy(true);
    ok(api.PUT("/admin/tokens/rate", { body: { usd_micros: n } }))
      .then(() => {
        toast.positive(t(pricesKeys.rate.saved, "Token rate saved"));
        onSaved();
      })
      .catch((err: unknown) => notifyFailure(err, t))
      .finally(() => setBusy(false));
  };
  return (
    <div className="flex flex-wrap items-center gap-2 text-sm text-ink">
      <label className="flex items-center gap-1.5">
        {t(pricesKeys.rate, "A token is worth $")}
        <Input type="number" inputMode="decimal" min={0} step="any" size={size} className="w-28 tabular-nums" aria-invalid={n === undefined || n === 0 || undefined} value={typed} onChange={(e) => setTyped(e.target.value)} />
      </label>
      <Button type="button" variant="outline" size={button("sm")} disabled={busy || n === undefined || n === 0 || n === rate.usd_micros} onClick={save}>
        {t(pricesKeys.rate.save, "Set")}
      </Button>
      <span className="text-xs text-ink-soft">{t(pricesKeys.rate.by, "{usd} since {at}, by {by}", { usd: usd(rate.usd_micros), at: formatDateTime(rate.set_at, locale), by: rate.set_by })}</span>
    </div>
  );
}
