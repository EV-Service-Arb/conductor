"use client";

import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@evinvest/uikit";
import { ChevronRight } from "lucide-react";
import { Fragment } from "react";

import type { LatLng } from "@/shared/api/schema";

import { useReport } from "../model/placement";

/** What the map's study says of a site, a draft there named `name` scored in it: rows of the card it sits in, folded. */
export function SiteReport({ at, name }: { at: LatLng; name: string | null }) {
  const report = useReport(at, name);
  if (report === null) return null;
  return (
    <Collapsible className="flex flex-col gap-1 text-xs">
      <CollapsibleTrigger className="group flex items-center gap-1 text-left text-ink-mid hover:text-ink">
        <ChevronRight className="size-3.5 shrink-0 transition-transform group-data-[state=open]:rotate-90" />
        <span className="min-w-0 flex-1 truncate">{report.title}</span>
        <span className="tabular-nums text-ink">{report.rows[0]?.value}</span>
      </CollapsibleTrigger>
      <CollapsibleContent className="flex flex-col gap-1">
        <dl className="grid grid-cols-2 gap-x-3 gap-y-0.5">
          {report.rows.map((r) => (
            <Fragment key={r.label}>
              <dt className="min-w-0 text-ink-soft">
                {r.label}
                {r.sub !== null && <span className="block truncate text-ink-soft/80">{r.sub}</span>}
              </dt>
              <dd className="text-right text-ink tabular-nums">{r.value}</dd>
            </Fragment>
          ))}
        </dl>
        <p className="text-ink-soft">{report.note}</p>
      </CollapsibleContent>
    </Collapsible>
  );
}
