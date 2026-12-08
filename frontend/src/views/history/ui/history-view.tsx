"use client";

import { Skeleton } from "@evinvest/uikit";

import { useGmails, useSelection } from "@/entities/gmb";
import { FleetLog, GbpLog } from "@/features/gbp-log";
import { history, useT } from "@/shared/i18n";
import { ViewLink } from "@/shared/lib/location";

/** Profile History's changes: the outline's selected GBPs', newest first; or one GBP's (`gmb`). */
export function HistoryView({ gmb }: { gmb: number | null }) {
  const t = useT();
  const selection = useSelection();
  const gmails = useGmails();
  const of = gmb === null || gmails.status !== "ok" ? undefined : gmails.data.gmbs.find((g) => g.id === gmb);
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
      <div className="mx-auto flex w-full max-w-3xl flex-col">
        <header className="flex items-baseline gap-3 px-4 pt-5 pb-1">
          <h1 className="min-w-0 flex-1 truncate text-lg font-semibold text-ink">{gmb === null ? t(history.changes, "Changes") : (of?.name ?? `GBP ${gmb}`)}</h1>
          {gmb !== null && (
            <ViewLink to={{ view: "review_archive.mine.gmb", params: { gmb } }} className="shrink-0 text-sm text-ink-soft hover:text-ink">
              {t(history.reviews, "Reviews")}
            </ViewLink>
          )}
        </header>
        {gmb !== null ? <GbpLog key={gmb} gmb={gmb} /> : selection === null ? <Skeleton className="m-4 h-64" /> : <FleetLog gmbs={selection.selected.map((l) => l.gmb)} />}
      </div>
    </div>
  );
}
