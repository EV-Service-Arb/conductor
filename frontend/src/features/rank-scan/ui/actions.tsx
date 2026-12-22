"use client";

import { useResource } from "@evinvest/api/react";
import { Badge, Button, ConfirmDialog, Input, Item, ItemActions, ItemContent, ItemTitle, SectionLabel, Skeleton } from "@evinvest/uikit";
import { ExternalLink, Sparkles } from "lucide-react";
import { useState } from "react";

import { KitTargetSegment, LANG, categoryName, categoryOf, googleName, openWindow, useCategories, useGmails } from "@/entities/gmb";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import { Refused, api, ok } from "@/shared/api";
import type { Category, CategorySettings, Gmb, ScanAction } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

import { scanKeys } from "../model/scan";

type Adds = Extract<ScanAction["apply"], { kind: "add_category" | "add_keyword" }>;

/** What to change, read off scan `id` of `gmb` by the model when pressed, at its price; kept, so reopening reads it free. */
export function Actions({ id, gmb }: { id: number; gmb: Gmb }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const held = useTokens();
  const spend = useSpendConfirm();
  const res = useResource(api, "/scans/{id}/actions", { params: { path: { id } } });
  const categories = useCategories();
  const [busy, setBusy] = useState(false);
  if (res.status === "error") return <ErrorState failure={res.failure} onRetry={res.reload} />;
  if (res.status === "loading" || categories.status !== "ok") return <Skeleton className="h-16" />;
  const { kept, own, run, stuck } = res.data;
  const placed = categoryOf(gmb, categories.data);
  const category = placed.status === "set_up" ? placed.category : null;
  const blocked = stuck ?? (!own && held.status === "ok" && held.data.reach <= 0 ? t(scanKeys.actions.broke, "Nothing left to spend") : null);
  const read = () =>
    void spend.ask(run ?? undefined, async () => {
      setBusy(true);
      try {
        await ok(api.POST("/scans/{id}/actions", { params: { path: { id } } }));
      } catch (e) {
        notifyFailure(e, t);
      } finally {
        setBusy(false);
        res.reload();
      }
    });
  const price = own ? t(scanKeys.actions.own, "on your own model") : run === null ? null : t(scanKeys.actions.cost, "at most {n}", { n: usd(run) });
  return (
    <section className="flex flex-col gap-2">
      <SectionLabel as="h4" className="flex items-baseline gap-2">
        {t(scanKeys.actions, "Actions")}
        <span className="flex-1" />
        {kept !== null && <span className="text-xs font-normal text-ink-soft">{t(scanKeys.actions.read, "read {at}", { at: formatDateTime(kept.written_at, locale) })}</span>}
      </SectionLabel>
      {kept === null && <p className="text-xs text-ink-soft">{t(scanKeys.actions.what, "What to change, read off this scan by the model: who ranks above yours where, against its profile and its category. Each action says what of the scan it rests on.")}</p>}
      <Button variant={kept === null ? "primary" : "outline"} size={button("sm")} disabled={busy || held.status !== "ok"} {...(blocked !== null && { disabledReason: blocked })} onClick={read}>
        <Sparkles aria-hidden />
        {busy ? t(scanKeys.actions.busy, "Reading") : [kept === null ? t(scanKeys.actions.analyse, "Analyse") : t(scanKeys.actions.again, "Read again"), blocked === null && price].filter(Boolean).join(" · ")}
      </Button>
      {spend.dialog}
      {kept !== null && (
        <>
          <div className="flex flex-col gap-1 rounded-panel border border-border p-3 text-xs">
            <p className="text-sm text-ink">{kept.summary}</p>
            {kept.lacking.map((l) => (
              <p key={l} className="text-ink-soft">
                {t(scanKeys.actions.lacking, "Not known: {what}", { what: l })}
              </p>
            ))}
          </div>
          {kept.actions.map((a, i) => (
            <Action key={i} action={a} gmb={gmb} category={category} reload={categories.reload} />
          ))}
        </>
      )}
    </section>
  );
}

function Action({ action: a, gmb, category, reload }: { action: ScanAction; gmb: Gmb; category: Category | null; reload: () => void }) {
  const t = useT();
  return (
    <Item asChild variant="outline" size="sm" className="items-start">
      <article>
        <ItemContent className="text-xs">
          <ItemTitle>{a.title}</ItemTitle>
          <p className="text-ink-soft">{a.evidence}</p>
          <p className="text-ink-soft">{t(scanKeys.actions.effect, "Moves: {effect}", { effect: a.effect })}</p>
          {(a.apply.kind === "add_category" || a.apply.kind === "add_keyword") && <Add adds={a.apply} gmb={gmb} category={category} reload={reload} />}
          {a.apply.kind === "review_kit" && <Kit gmb={gmb.id} />}
        </ItemContent>
        <ItemActions>
          <Badge tone={a.effort === "quick" ? "positive" : "neutral"}>{a.effort === "quick" ? t(scanKeys.actions.quick, "quick") : t(scanKeys.actions.medium, "medium")}</Badge>
        </ItemActions>
      </article>
    </Item>
  );
}

/** An addition to the GBP's category: every GBP of it and its studies move with it, so the confirmation says so. */
function Add({ adds, gmb, category, reload }: { adds: Adds; gmb: Gmb; category: Category | null; reload: () => void }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const gmails = useGmails();
  const [asked, setAsked] = useState(false);
  const [weight, setWeight] = useState("");
  const [moved, setMoved] = useState(false);
  if (category === null) return <p className="text-accent-warn">{t(scanKeys.actions.unset, "Its category is not set up: set it up to apply this")}</p>;
  const head = category.head;
  const name = categoryName(category.trade, category.country, locale);
  const lang = LANG[category.country];
  const there = adds.kind === "add_category" ? head.additional.some((x) => x.google.id === adds.gcid) : head.keywords.some((k) => k.text === adds.text);
  const n = gmails.status === "ok" ? gmails.data.gmbs.filter((g) => g.trade === category.trade.id && g.country?.code === category.country).length : null;
  const what = adds.kind === "add_category" ? adds.name : `‘${adds.text}’`;
  const browser = adds.kind === "add_category" && gmb.tabs.some((x) => x.tab === "browser");
  const apply = async () => {
    const settings: CategorySettings = { additional: head.additional.map((x) => ({ id: x.google.id, weight: x.weight })), keywords: head.keywords, excluded: head.excluded, demand: head.demand };
    if (adds.kind === "add_category") {
      const w = Number(weight);
      if (weight === "" || !(w > 0)) throw new Error(t(scanKeys.actions.weigh.missing, "Give it a weight above 0: a weight is a person's to give"));
      settings.additional.push({ id: adds.gcid, weight: w });
    } else settings.keywords = [...head.keywords, { text: adds.text, weight: null }];
    try {
      await ok(api.PUT("/categories/{trade}/{country}", { params: { path: { trade: category.trade.id, country: category.country }, query: { head: String(head.id) } }, body: settings }));
    } catch (e) {
      if (e instanceof Refused && e.failure.code === "conflict") return setMoved(true);
      notifyFailure(e, t);
      throw e;
    }
    reload();
  };
  return (
    <div className="flex flex-col gap-1">
      {adds.kind === "add_category" && (
        <p className="flex flex-wrap items-center gap-2 text-ink-soft">
          {t(scanKeys.actions.google, "Then add it in the GBP's Google profile too: nothing of ours writes there.")}
          {browser && (
            <Button variant="ghost" size={button("xs")} onClick={() => openWindow({ kind: "gbp", gmb: gmb.id, tab: "browser" })}>
              <ExternalLink aria-hidden />
              {t(scanKeys.actions.browser, "Open in its browser")}
            </Button>
          )}
        </p>
      )}
      {moved ? (
        <p className="flex flex-wrap items-center gap-2 text-accent-warn">
          {t(scanKeys.actions.moved, "{category} changed since it was read: nothing was added.", { category: name })}
          <Button
            variant="outline"
            size={button("xs")}
            onClick={() => {
              setMoved(false);
              reload();
            }}
          >
            {t(scanKeys.actions.reread, "Read again")}
          </Button>
        </p>
      ) : there ? (
        <Badge tone="positive" className="self-start">
          {t(scanKeys.actions.there, "In {category}", { category: name })}
        </Badge>
      ) : (
        <Button variant="outline" size={button("xs")} className="self-start" onClick={() => setAsked(true)}>
          {t(scanKeys.actions.apply, "Apply · add to {category}", { category: name })}
        </Button>
      )}
      <ConfirmDialog
        open={asked}
        onOpenChange={setAsked}
        title={t(scanKeys.actions.confirm, "Add {what} to {category}?", { what, category: name })}
        description={
          <>
            {n === null ? "…" : t(scanKeys.actions.confirm.body, "Adds {what} to {category}: {n, plural, one {its # GBP} other {all # GBPs}} and its studies, not this GBP alone.", { what, category: name, n })}
            {adds.kind === "add_keyword" && ` ${t(scanKeys.actions.confirm.unscored, "Scanned, not scored, until it is weighed in the category.")}`}
            {adds.kind === "add_category" && (
              <span className="mt-3 flex flex-col gap-2">
                <span>{t(scanKeys.actions.weigh.what, "A weight is what one competitor found under {tier} counts for in this category's studies, against one found under {trade}.", { tier: adds.name, trade: googleName(category.trade, lang) })}</span>
                <span className="text-ink">
                  {t(scanKeys.actions.weigh.now, "Its tiers now: {tiers}", { tiers: [`${googleName(category.trade, lang)} 1`, ...head.additional.map((x) => `${googleName(x.google, lang)} ${x.weight}`)].join(" · ") })}
                </span>
                <label className="flex items-center gap-2 text-ink">
                  {t(scanKeys.actions.weigh, "Weight of one {tier}", { tier: adds.name })}
                  <Input type="number" min={0} step={0.1} inputMode="decimal" className="w-24" value={weight} onChange={(e) => setWeight(e.target.value)} />
                </label>
                <span>{t(scanKeys.actions.weigh.suggested, "The model suggests {weight}: {why}", { weight: adds.weight, why: adds.weight_why })}</span>
              </span>
            )}
          </>
        }
        confirmLabel={t(scanKeys.actions.add, "Add")}
        labels={{ cancel: t(scanKeys.actions.cancel, "Cancel") }}
        onConfirm={apply}
      />
    </div>
  );
}

/** The GBP's review kit, where its QR leads: drafts to pick from is what asks for reviews. */
function Kit({ gmb }: { gmb: number }) {
  const kit = useResource(api, "/gmbs/{id}/kit", { params: { path: { id: gmb }, query: { since: 0 } } });
  if (kit.status === "error") return <ErrorState failure={kit.failure} onRetry={kit.reload} />;
  if (kit.status === "loading") return <Skeleton className="h-8" />;
  return <KitTargetSegment gmb={gmb} kit={kit.data} onSet={kit.reload} />;
}
