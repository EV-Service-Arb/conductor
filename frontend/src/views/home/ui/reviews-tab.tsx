"use client";

import { useResource } from "@evinvest/api/react";
import { Button, Count, Input, Skeleton, ToggleGroup, ToggleGroupItem, cn, toast } from "@evinvest/uikit";
import { ChevronRight, ExternalLink, RefreshCw, Search } from "lucide-react";
import { useState } from "react";

import { LiveReviews, type Listed, TradePicker, gmbsOf, setTrades, trades, useGmbTags, useGmails, useMailCases, useUndoable, windowKeys } from "@/entities/gmb";
import { over } from "@/entities/mail";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import { DraftReplies, DraftReply, ReplyDraft, type Replies, useReplies } from "@/features/answer-review";
import { ok, reviewArchive } from "@/shared/api";
import type { Gmb, MailCase, ReviewScorecardRow } from "@/shared/api/schema";
import type { Board, BoardCard, LocationSummary, RunDto } from "@/shared/api/services/review_archive";
import { useLocale, useT } from "@/shared/i18n";
import { ViewLink } from "@/shared/lib/location";
import { ago } from "@/shared/lib/time";
import { EmptyState } from "@/shared/ui/empty-state";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";

import { Scorecard, useScorecard } from "./scorecard";

const SHOWN = 20;
const DAY_MS = 24 * 3600 * 1000;
const WEEK_MS = 7 * DAY_MS;

type Filter = "non_five" | "unresponded" | "new_7d";
const FILTERS: readonly Filter[] = ["non_five", "unresponded", "new_7d"];

/** Its reviews as review_archive tracks them (02c). */
export function ReviewsTab({ listed }: { listed: Listed }) {
  const cases = useMailCases();
  const open = cases.status === "ok" ? cases.data.cases.filter((c) => c.topic === "reviews" && gmbsOf(c).includes(listed.gmb.id) && !over(c)) : [];
  const card = useScorecard(listed.gmb.id);
  const ours = card.status === "ok" ? card.data.rows[0] : undefined;
  return (
    <div className="flex flex-col">
      <div className="px-5 pt-5">
        <Scorecard card={card} />
      </div>
      <Archived listed={listed} asked={open.length === 1 ? open[0] : undefined} ours={ours} />
    </div>
  );
}

/** `asked`: the case its gone reviews are asked back in; `ours`: its row of the scorecard. */
function Archived({ listed, asked, ours }: { listed: Listed; asked: MailCase | undefined; ours: ReviewScorecardRow | undefined }) {
  const t = useT();
  const overview = useResource(reviewArchive, "/me/overview");
  if (overview.status === "loading") return <Skeleton className="m-4 h-96" />;
  if (overview.status === "error")
    return (
      <div className="p-4">
        <ErrorState failure={overview.failure} onRetry={overview.reload} />
      </div>
    );
  const summary = overview.data.flatMap((g) => g.gmbs).find((g) => g.id === listed.gmb.id);
  // a GBP the archive was never told of (a draft, one with no place) has no track
  if (summary === undefined)
    return (
      <div className="p-6">
        <EmptyState title={t(windowKeys.reviews.unknown, "The archive does not track this GBP")} description={t(windowKeys.reviews.unknownWhy, "Only a verified GBP on Maps has its reviews archived.")} />
      </div>
    );
  return <Tracked gbp={listed.gmb} track={summary.track} reloadTrack={overview.reload} asked={asked} ours={ours} />;
}

function Tracked({ gbp, track, reloadTrack, asked, ours }: { gbp: Gmb; track: LocationSummary; reloadTrack: () => void; asked: MailCase | undefined; ours: ReviewScorecardRow | undefined }) {
  const t = useT();
  const locale = useLocale();
  const gmb = gbp.id;
  const path = { gmb, target: track.target.id };
  const board = useResource(reviewArchive, "/me/gmbs/{gmb}/tracks/{target}/board", { params: { path } });
  const runs = useResource(reviewArchive, "/me/gmbs/{gmb}/tracks/{target}/runs", { params: { path, query: { limit: 30 } } });
  const drafted = useReplies(gmb);
  const spend = useSpendConfirm();
  const held = useTokens();
  const [query, setQuery] = useState("");
  const [on, setOn] = useState<ReadonlySet<Filter>>(new Set());
  const [all, setAll] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [now] = useState(() => Date.now());
  if (board.status === "loading") return <Skeleton className="m-4 h-96" />;
  if (board.status === "error")
    return (
      <div className="p-4">
        <ErrorState failure={board.failure} onRetry={board.reload} />
      </div>
    );
  const replies = drafted.status === "ok" ? { ...drafted.data, gmb, target: track.target.id, reload: drafted.reload } : null;
  const b: Board = board.data;
  const everything = [...b.snapshotted, ...b.suspended, ...b.reinstating, ...b.removed];
  const test: Record<Filter, (c: BoardCard) => boolean> = {
    non_five: (c) => c.review.rating === null || c.review.rating < 5,
    unresponded: (c) => c.review.reply === null,
    new_7d: (c) => c.review.published_est !== null && now - Date.parse(c.review.published_est) <= WEEK_MS,
  };
  const needle = query.trim().toLowerCase();
  const keep = (c: BoardCard) => [...on].every((f) => test[f](c)) && (needle === "" || `${c.review.author} ${c.review.text ?? ""}`.toLowerCase().includes(needle));
  const [pending, answered] = [b.snapshotted.filter((c) => keep(c) && c.review.reply === null), b.snapshotted.filter((c) => keep(c) && c.review.reply !== null)];
  const filterName = {
    non_five: t(windowKeys.reviews.nonFive, "Non-5★"),
    unresponded: t(windowKeys.reviews.unresponded, "Unresponded"),
    new_7d: t(windowKeys.reviews.new7d, "New 7d"),
  } satisfies Record<Filter, string>;
  // the archive says a scan's steps, the first screen's three among them; their price is ours
  const prices = held.status === "ok" ? held.data.prices : undefined;
  const [open, reviews, sort, step] = [prices?.["walk.open"], prices?.["walk.reviews"], prices?.["walk.sort"], prices?.["walk.step"]];
  const scanCost = open === undefined || reviews === undefined || sort === undefined || step === undefined ? undefined : open + reviews + sort + Math.max(0, track.scan_steps - 3) * step;
  const scan = () =>
    void spend.ask(scanCost, async () => {
      setScanning(true);
      try {
        await ok(reviewArchive.POST("/me/gmbs/{gmb}/tracks/{target}/scan", { params: { path } }));
        toast(t(windowKeys.reviews.scanQueued, "Scan queued"));
      } catch (e) {
        notifyFailure(e, t);
      } finally {
        setScanning(false);
      }
      reloadTrack();
    });
  const scanBlocked = track.scan !== null ? t(windowKeys.reviews.scanBusy, "A scan is already under way") : undefined;
  const dot = track.last_run_status === "ok" ? "bg-positive" : track.last_run_status === "partial" ? "bg-accent-warn" : "bg-accent-error";
  return (
    <div className="@container flex flex-col gap-4 p-5">
      {spend.dialog}
      <div className="flex flex-wrap items-center gap-2">
        <span className="rounded-md border border-border px-2.5 py-1 text-xs text-ink" title={track.target.label}>
          {track.target.lang} · {track.target.kind === "maps" ? "Google Maps" : "Business Profile"}
        </span>
        <span className="relative">
          <Search aria-hidden className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-ink-soft" />
          <Input size="sm" className="w-44 pl-8" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t(windowKeys.reviews.search, "Text or author")} aria-label={t(windowKeys.reviews.search, "Text or author")} />
        </span>
        <ToggleGroup type="multiple" variant="outline" size="xs" value={[...on]} onValueChange={(v) => setOn(new Set(v as Filter[]))}>
          {FILTERS.map((f) => (
            <ToggleGroupItem key={f} value={f}>
              {filterName[f]} <Count count={everything.filter(test[f]).length} />
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <span className="flex-1" />
        {track.last_run_at !== null && track.last_run_status !== null && (
          <span className="flex items-center gap-1.5 text-xs text-ink-soft" title={track.last_run_error ?? undefined}>
            <span aria-hidden className={cn("size-1.5 rounded-full", dot)} />
            {t(windowKeys.reviews.lastRun, "last run {ago} · {status}", { ago: ago(track.last_run_at, locale), status: track.last_run_status })}
          </span>
        )}
        <Button size="sm" variant="outline" disabled={scanning} {...(scanBlocked !== undefined && { disabledReason: scanBlocked })} onClick={scan}>
          <RefreshCw aria-hidden className={cn(scanning && "animate-spin")} />
          {t(windowKeys.reviews.scan, "Scan now")}
          {scanCost !== undefined && <span className="text-ink-soft">{t(windowKeys.reviews.scanCost, "· {n}", { n: usd(scanCost) })}</span>}
        </Button>
      </div>
      <div className="grid grid-cols-1 items-start gap-4 @3xl:grid-cols-[repeat(2,minmax(15rem,1fr))_16rem]">
        <section className="flex min-w-0 flex-col gap-2">
          <ColumnHead tone="bg-positive" name={t(windowKeys.reviews.active, "Active")} n={b.snapshotted.length} note={track.listed !== null ? t(windowKeys.reviews.listed, "listed by Google {n}", { n: track.listed }) : undefined} />
          <Group tone="bg-accent-warn" name={t(windowKeys.reviews.notResponded, "Not responded")} n={pending.length}>
            {replies !== null && <DraftReplies replies={replies} reviews={pending.map((c) => c.review)} />}
          </Group>
          {drafted.status === "error" && <ErrorState failure={drafted.failure} onRetry={drafted.reload} />}
          {gbp.trade === null && pending.length > 0 && <NoTrade gbp={gbp} />}
          <List cards={pending} replies={replies} all={all} onAll={() => setAll(true)} gmb={gmb} reload={board.reload} track={reloadTrack} />
          <Group tone="bg-ink-faint" name={t(windowKeys.reviews.responded, "Responded")} n={answered.length} />
          <List cards={answered} replies={null} compact all={all} onAll={() => setAll(true)} gmb={gmb} reload={board.reload} track={reloadTrack} />
        </section>
        <section className="flex min-w-0 flex-col gap-2 @max-3xl:order-first">
          <ColumnHead tone="bg-accent-error" name={t(windowKeys.reviews.needsAction, "Suspended · Reinstating · To remove")} n={b.suspended.length + b.reinstating.length + b.removed.length} note={t(windowKeys.reviews.needsActionNote, "missing from Google, or flagged by us")} />
          <Button size="sm" variant="outline" planned={t(windowKeys.reviews.appealAll, "Send an appeal for every suspended review")}>
            {t(windowKeys.reviews.appealAllButton, "Appeal {n} suspended", { n: b.suspended.length })}
          </Button>
          <Group tone="bg-accent-error" name={t(windowKeys.reviews.suspended, "Suspended")} n={b.suspended.length}>
            {b.suspended.length > 0 && <Asked c={asked} />}
          </Group>
          <List cards={b.suspended.filter(keep)} replies={null} all={all} onAll={() => setAll(true)} gmb={gmb} reload={board.reload} track={reloadTrack} />
          <Group tone="bg-accent-warn" name={t(windowKeys.reviews.reinstating, "Reinstating")} n={b.reinstating.length}>
            {b.reinstating.length > 0 && <Asked c={asked} />}
          </Group>
          <List cards={b.reinstating.filter(keep)} replies={null} all={all} onAll={() => setAll(true)} gmb={gmb} reload={board.reload} track={reloadTrack} />
          <Group tone="bg-ink-faint" name={t(windowKeys.reviews.toRemove, "To remove")} n={b.removed.length} />
          <List cards={b.removed.filter(keep)} replies={null} all={all} onAll={() => setAll(true)} gmb={gmb} reload={board.reload} track={reloadTrack} />
        </section>
        <Stats track={track} runs={runs.status === "ok" ? runs.data : null} gmb={gmb} board={b} now={now} ours={ours} />
      </div>
    </div>
  );
}

function ColumnHead({ tone, name, n, note }: { tone: string; name: string; n: number; note?: string | undefined }) {
  return (
    <div className="flex flex-col gap-0.5">
      <h3 className="flex items-center gap-2 text-sm font-semibold text-ink">
        <span aria-hidden className={cn("size-2 rounded-full", tone)} />
        {name}
        <Count count={n} />
      </h3>
      {note && <p className="text-xs text-ink-soft">{note}</p>}
    </div>
  );
}

function Group({ tone, name, n, children }: { tone: string; name: string; n: number; children?: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-2 pt-1 font-mono text-xs text-ink-soft uppercase">
      <span aria-hidden className={cn("size-1.5 rounded-full", tone)} />
      {name}
      <Count count={n} />
      <span className="flex-1" />
      {children}
    </div>
  );
}

/** What its replies lack, set where they are written. */
function NoTrade({ gbp }: { gbp: Gmb }) {
  const t = useT();
  const undoable = useUndoable();
  const { reload } = useGmails();
  const give = async (trade: string | null) => {
    try {
      undoable(await setTrades([gbp], trade, t));
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      reload();
    }
  };
  return (
    <div className="flex flex-col items-start gap-1.5 rounded-lg border border-border px-3 py-2 text-xs text-ink-soft">
      {t(windowKeys.reviews.noTrade, "A reply names one of its services. Set its trade: they are the keywords of that category.")}
      <TradePicker value={null} onPick={(trade) => void give(trade)} prompt={t(windowKeys.reviews.setTrade, "Set its trade")} label={t(trades.trade, "Trade")} country={gbp.country?.code ?? null} className="max-w-56" />
    </div>
  );
}

/** The way from reviews gone to their case with Google. */
function Asked({ c }: { c: MailCase | undefined }) {
  const t = useT();
  if (c === undefined) return null;
  return (
    <Button asChild variant="link" size="xs" className="font-sans normal-case">
      <ViewLink to={{ view: "email", params: { case: c.id } }}>
        {t(windowKeys.reviews.case, "Their case")}
        <ChevronRight aria-hidden />
      </ViewLink>
    </Button>
  );
}

function List({ cards, replies, compact = false, all, onAll, gmb, reload, track }: { cards: BoardCard[]; replies: Replies | null; compact?: boolean; all: boolean; onAll: () => void; gmb: number; reload: () => void; track: () => void }) {
  const t = useT();
  const shown = all ? cards : cards.slice(0, SHOWN);
  return (
    <>
      {shown.map((c) => (
        <Card key={c.review.id} card={c} replies={replies} compact={compact} gmb={gmb} reload={reload} track={track} />
      ))}
      {shown.length < cards.length && (
        <Button variant="link" size="xs" className="self-start" onClick={onAll}>
          {t(windowKeys.reviews.more, "+ {n} more", { n: cards.length - shown.length })}
        </Button>
      )}
    </>
  );
}

/** A review: by its state a card with what can be done to it, or a line. `replies`: where it may be replied to. */
function Card({ card: { review: r, reinstatement }, replies, compact, gmb, reload, track }: { card: BoardCard; replies: Replies | null; compact: boolean; gmb: number; reload: () => void; track: () => void }) {
  const t = useT();
  const locale = useLocale();
  const [busy, setBusy] = useState(false);
  const age = r.published_est !== null ? ago(r.published_est, locale) : r.published_raw;
  const appeal = async () => {
    setBusy(true);
    try {
      await ok(reviewArchive.PUT("/me/gmbs/{gmb}/reinstatements/{review}", { params: { path: { gmb, review: r.id } } }));
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
    }
    reload();
    track();
  };
  const stars = r.rating === null ? t(windowKeys.reviews.unrated, "no stars") : `★${r.rating}`;
  if (compact)
    return (
      <p className="flex items-baseline gap-2 border-b border-border-subtle py-1 text-xs">
        <span className="shrink-0 text-ink">{r.author}</span>
        <span className="shrink-0 text-ink-soft tabular-nums">{stars}</span>
        <span className="min-w-0 flex-1 truncate text-ink-soft">{r.text}</span>
        <span className="shrink-0 text-ink-faint">{age}</span>
      </p>
    );
  const gone = r.gone_at !== null;
  const drafted = replies?.drafts.some((d) => d.review === r.source_review_id) === true;
  return (
    <article className="flex flex-col gap-1.5 rounded-lg border border-border p-3">
      <header className="flex items-baseline gap-2 text-sm">
        {r.author_url !== null ? (
          <Button asChild variant="link" size="sm" className="min-w-0 shrink">
            <a href={r.author_url} target="_blank" rel="noreferrer">
              <span className="truncate">{r.author}</span>
            </a>
          </Button>
        ) : (
          <span className="min-w-0 truncate font-medium text-ink">{r.author}</span>
        )}
        <span className={cn("tabular-nums", r.rating === 5 ? "text-ink" : "text-accent-warn")}>{stars}</span>
        <span className="flex-1" />
        <span className="shrink-0 text-xs text-ink-soft">{age}</span>
      </header>
      {r.text !== null && <p className="line-clamp-4 text-sm text-ink">{r.text}</p>}
      {r.reply !== null && (
        <p className="line-clamp-3 border-l-2 border-border pl-2 text-xs text-ink-soft">
          <span className="text-ink">{t(windowKeys.reviews.reply, "Owner")}: </span>
          {r.reply}
        </p>
      )}
      {drafted && <ReplyDraft replies={replies!} review={r} />}
      <footer className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-ink-soft">
        {r.capture_url !== null ? (
          <Button asChild variant="link" size="xs">
            <a href={`/api/review_archive${r.capture_url}`} target="_blank" rel="noreferrer">
              {t(windowKeys.reviews.snapshot, "Snapshot")}
              <ExternalLink aria-hidden />
            </a>
          </Button>
        ) : (
          r.capture_pending && <span>{t(windowKeys.reviews.snapshotPending, "snapshot pending")}</span>
        )}
        {gone && reinstatement === null && r.gone_at !== null && <span>{t(windowKeys.reviews.goneAt, "went missing {ago}", { ago: ago(r.gone_at, locale) })}</span>}
        {reinstatement !== null && <span>{t(windowKeys.reviews.appealSent, "appealed {ago}", { ago: ago(reinstatement.requested_at, locale) })}</span>}
        <span className="flex-1" />
        {replies !== null && !drafted && <DraftReply replies={replies} review={r} />}
        {gone && reinstatement === null && r.rating === 5 && (
          <>
            <Button size="xs" variant="ghost" planned={t(windowKeys.reviews.appealPlanned, "Send the appeal to Google from here")}>
              {t(windowKeys.reviews.appealButton, "Appeal")}
            </Button>
            <Button size="xs" variant="outline" disabled={busy} onClick={() => void appeal()}>
              {t(windowKeys.reviews.appealDone, "Mark appealed")}
            </Button>
          </>
        )}
        {gone && reinstatement === null && r.rating !== 5 && (
          <Button size="xs" variant="ghost" planned={t(windowKeys.reviews.removalPlanned, "Ask Google to remove the review")}>
            {t(windowKeys.reviews.removal, "Request removal")}
          </Button>
        )}
      </footer>
    </article>
  );
}

/** Its reviews posted each UTC day of the last 30, today last, as their dates are estimated (the archive's `new_7d`); gone ones too. */
function postedPerDay(board: Board, now: number): { day: string; n: number }[] {
  const today = Math.floor(now / DAY_MS) * DAY_MS;
  const days = Array.from({ length: 30 }, (_, i) => new Date(today - (29 - i) * DAY_MS).toISOString().slice(0, 10));
  const posted = [board.snapshotted, board.suspended, board.removed, board.reinstating].flat().flatMap((c) => (c.review.published_est === null ? [] : [new Date(c.review.published_est).toISOString().slice(0, 10)]));
  return days.map((day) => ({ day, n: posted.filter((p) => p === day).length }));
}

function Stats({ track, runs, gmb, board, now, ours }: { track: LocationSummary; runs: RunDto[] | null; gmb: number; board: Board; now: number; ours: ReviewScorecardRow | undefined }) {
  const t = useT();
  const locale = useLocale();
  const { tags } = useGmbTags();
  const archive = tags.archive?.get(gmb);
  const tiles: [string, number][] = [
    [t(windowKeys.reviews.snapshotted, "Snapshotted"), track.live],
    [t(windowKeys.reviews.suspended, "Suspended"), track.suspended],
    [t(windowKeys.reviews.reinstating, "Reinstating"), track.reinstating],
    [t(windowKeys.reviews.removed, "Removed"), track.removed],
  ];
  const grafana = `/grafana/a/evmain-tilers-app/d/ra-location?var-gmb=${gmb}&var-target=${track.target.id}&var-api=${encodeURIComponent(`${window.location.origin}/api/review_archive/`)}`;
  const tone = { ok: "bg-positive", partial: "bg-accent-warn", failed: "bg-accent-error" };
  const perDay = postedPerDay(board, now);
  const most = Math.max(1, ...perDay.map((d) => d.n));
  return (
    <aside className="flex min-w-0 flex-col gap-3">
      <h3 className="flex items-baseline gap-2 text-sm font-semibold text-ink">
        {t(windowKeys.reviews.stats, "Stats")}
        <span className="text-xs font-normal text-ink-soft">{t(windowKeys.reviews.statsPeriod, "30 d")}</span>
        <span className="flex-1" />
        <Button asChild variant="link" size="xs">
          <a href={grafana} target="_blank" rel="noreferrer">
            Grafana
            <ExternalLink aria-hidden />
          </a>
        </Button>
      </h3>
      <div className="grid grid-cols-2 gap-2">
        {tiles.map(([name, n]) => (
          <div key={name} className="rounded-lg border border-border px-3 py-2">
            <p className="text-xs text-ink-soft">{name}</p>
            <p className="text-xl text-ink tabular-nums">{n}</p>
          </div>
        ))}
      </div>
      <div className="flex flex-col gap-1.5 rounded-lg border border-border p-3">
        <p className="text-xs text-ink-soft">{t(windowKeys.reviews.liveTitle, "Live reviews")}</p>
        {archive && <LiveReviews days={archive.live_30d} />}
      </div>
      <figure className="flex flex-col gap-1.5 rounded-lg border border-border p-3">
        <figcaption className="text-xs text-ink-soft">{t(windowKeys.reviews.perDay, "New reviews per day")}</figcaption>
        <div className="flex h-16 items-end gap-0.5">
          {perDay.map(({ day, n }) => (
            <span key={day} className="flex h-full flex-1 flex-col justify-end" title={t(windowKeys.reviews.perDay.day, "{day}: {n, plural, one {# review} other {# reviews}}", { day, n })}>
              {n === 0 ? <span className="h-px bg-border-subtle" /> : <span className="rounded-sm bg-accent-info" style={{ height: `${(n / most) * 100}%` }} />}
            </span>
          ))}
        </div>
        <p className="text-xs text-ink-soft">{t(windowKeys.reviews.perDay.dated, "as Google dates them")}</p>
      </figure>
      <div className="flex flex-col gap-1.5 rounded-lg border border-border p-3">
        <p className="text-xs text-ink-soft">{t(windowKeys.reviews.runs, "Runs")}</p>
        {runs !== null && runs.length > 0 && (
          <div className="flex gap-0.5">
            {[...runs].reverse().map((r) => (
              <span
                key={r.id}
                className={cn("h-2.5 flex-1 rounded-sm", r.status === null ? "bg-hover" : tone[r.status])}
                title={t(windowKeys.reviews.run, "{when} · {seen} seen, {new} new, {gone} gone", { when: ago(r.started_at, locale), seen: r.seen, new: r.new, gone: r.gone })}
              />
            ))}
          </div>
        )}
      </div>
      {ours !== undefined && <Shown readings={ours.readings} />}
    </aside>
  );
}

/** The rating and count Google showed at each read of the last 90 days, a line over their span. */
function Shown({ readings }: { readings: ReviewScorecardRow["readings"] }) {
  const t = useT();
  const rated = readings.flatMap((r) => (r.rating === null ? [] : [{ at: Date.parse(r.at), rating: r.rating }]));
  const [first, last] = [rated[0], rated[rated.length - 1]];
  const span = first !== undefined && last !== undefined ? Math.max(1, last.at - first.at) : 1;
  const [lo, hi] = [Math.min(...rated.map((r) => r.rating)), Math.max(...rated.map((r) => r.rating))];
  const y = (v: number) => (hi === lo ? 12 : 22 - ((v - lo) / (hi - lo)) * 20);
  return (
    <figure className="flex flex-col gap-1.5 rounded-lg border border-border p-3">
      <figcaption className="flex justify-between text-xs text-ink-soft">
        {t(windowKeys.reviews.shown, "The rating Google shows, over time")}
        {first !== undefined && last !== undefined && <span className="text-ink tabular-nums">{`${first.rating.toFixed(1)} → ${last.rating.toFixed(1)}`}</span>}
      </figcaption>
      {rated.length > 1 && (
        <svg aria-hidden viewBox="0 0 270 24" preserveAspectRatio="none" className="h-6 w-full text-accent-info">
          <polyline fill="none" stroke="currentColor" strokeWidth="1.5" points={rated.map((r) => `${(((first === undefined ? 0 : r.at - first.at) / span) * 270).toFixed(1)},${y(r.rating).toFixed(1)}`).join(" ")} />
        </svg>
      )}
      <p className="text-xs text-ink-soft">{t(windowKeys.reviews.shownReads, "{n, plural, =0 {not read in 90 d} one {read once in 90 d} other {# reads in 90 d}}, by a rank scan or a place asked", { n: readings.length })}</p>
    </figure>
  );
}
