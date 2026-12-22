"use client";

import { useResource } from "@evinvest/api/react";
import { Skeleton, Table, TableBody, TableCell, TableHead, TableHeader, TableRow, cn } from "@evinvest/uikit";

import { windowKeys } from "@/entities/gmb";
import { api } from "@/shared/api";
import type { ReviewScorecardRow } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { age, ago } from "@/shared/lib/time";
import { ErrorState } from "@/shared/ui/error-state";

export const useScorecard = (gmb: number) => useResource(api, "/gmbs/{id}/scorecard", { params: { path: { id: gmb } } });

/** The GBP's reviews against the rivals above it at the most cells of its latest ended scan. */
export function Scorecard({ card }: { card: ReturnType<typeof useScorecard> }) {
  const t = useT();
  const locale = useLocale();
  if (card.status === "loading") return <Skeleton className="h-32" />;
  if (card.status === "error") return <ErrorState failure={card.failure} onRetry={card.reload} />;
  const { scan, rows } = card.data;
  return (
    <section className="@container flex min-w-0 flex-col gap-2">
      <h3 className="flex flex-wrap items-baseline gap-x-2 text-sm font-semibold text-ink">
        {t(windowKeys.reviews.scorecard, "Against the rivals above it")}
        <span className="text-xs font-normal text-ink-soft">
          {scan === null
            ? t(windowKeys.reviews.scorecard.noScan, "no rank scan ended yet: its rivals are those a scan ranks above it")
            : t(windowKeys.reviews.scorecard.scan, "top {n} at the most points of the scan {ago} · {terms}", { n: rows.length - 1, ago: ago(scan.ended_at, locale), terms: scan.terms.join(", ") })}
        </span>
      </h3>
      <Table className="text-xs [--table-px:var(--spacing)] @md:text-sm @md:[--table-px:initial]">
        <TableHeader className="[&_th]:whitespace-normal @md:[&_th]:whitespace-nowrap">
          <TableRow>
            <TableHead className="hidden @md:table-cell" />
            <TableHead className="text-right">{t(windowKeys.reviews.scorecard.above, "Above it")}</TableHead>
            <TableHead className="text-right">{t(windowKeys.reviews.scorecard.reviews, "Reviews")}</TableHead>
            <TableHead className="text-right">{t(windowKeys.reviews.scorecard.rating, "Rating")}</TableHead>
            <TableHead className="text-right" title={t(windowKeys.reviews.scorecard.paceWhy, "Google's count's change a month, over the last 90 days' reads")}>
              {t(windowKeys.reviews.scorecard.pace, "Pace / mo")}
            </TableHead>
            <TableHead className="text-right">{t(windowKeys.reviews.scorecard.replied, "Replied")}</TableHead>
            <TableHead className="text-right">{t(windowKeys.reviews.scorecard.newest, "Newest")}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {rows.map((r) => (
            <Row key={r.place_id} r={r} />
          ))}
        </TableBody>
      </Table>
    </section>
  );
}

function Row({ r }: { r: ReviewScorecardRow }) {
  const t = useT();
  const locale = useLocale();
  const ours = r.archive !== null;
  const none = <span className="text-ink-faint">–</span>;
  const pace = {
    held: r.pace.state === "held" && `${r.pace.per_month >= 0 ? "+" : ""}${r.pace.per_month.toFixed(1)}`,
    read_once: t(windowKeys.reviews.scorecard.readOnce, "read once"),
    short: r.pace.state === "short" && t(windowKeys.reviews.scorecard.short, "{days} d of reads", { days: Math.round(r.pace.days) }),
    unread: none,
  }[r.pace.state];
  const a = r.archive;
  const [replied, newest] =
    a === null
      ? [none, none]
      : a.state === "read"
        ? [`${a.replied}/${a.live}`, a.newest === null ? none : age(a.newest, locale)]
        : [
            <span key="why" className="text-ink-soft" title={a.state === "failed" ? a.detail : undefined}>
              {a.state === "failed" ? t(windowKeys.reviews.scorecard.failed, "archive down") : t(windowKeys.reviews.scorecard.untracked, "not tracked")}
            </span>,
            none,
          ];
  const name = r.name ?? r.place_id;
  return (
    <>
      {/* under a narrow pane its name is a line of its own above its figures, so they all fit */}
      <TableRow className="border-b-0 @md:hidden">
        <TableCell colSpan={6} className={cn("max-w-0 truncate pb-0", ours && "font-semibold")} title={name}>
          {name}
        </TableCell>
      </TableRow>
      <TableRow>
        <TableCell className={cn("hidden max-w-56 truncate @md:table-cell", ours && "font-semibold")} title={name}>
          {name}
        </TableCell>
        <TableCell className="text-right tabular-nums">{r.above === null ? none : `${r.above.cells}/${r.above.of}`}</TableCell>
        <TableCell className="text-right tabular-nums">{r.reviews ?? none}</TableCell>
        <TableCell className="text-right tabular-nums">{r.rating === null ? none : `★${r.rating.toFixed(1)}`}</TableCell>
        <TableCell className={cn("text-right tabular-nums", r.pace.state !== "held" && "text-ink-soft")}>{pace}</TableCell>
        <TableCell className="text-right tabular-nums">{replied}</TableCell>
        <TableCell className="text-right">{newest}</TableCell>
      </TableRow>
    </>
  );
}
