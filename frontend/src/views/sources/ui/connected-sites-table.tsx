"use client";

import { Badge, Table, TableBody, TableCard, TableCell, TableHead, TableHeader, TableRow } from "@evinvest/uikit";

import type { ConnectedSite } from "@/entities/source";
import type { SourceState } from "@/shared/api/schema";
import { type T, useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { connected } from "../model/i18n";
import { sources } from "@/entities/source";

const STATE_TONE = { unset: "neutral", live: "positive", empty: "neutral", withdrawn: "neutral", down: "error" } as const;

/** Every active site key: what its landing says of itself, beside what sites saw of it. */
export function ConnectedSitesTable({ sites }: { sites: ConnectedSite[] }) {
  const t = useT();
  return (
    <TableCard>
      <Table variant="card">
        <TableHeader>
          <TableRow>
            <TableHead>{t(sources.keyId, "Key id")}</TableHead>
            <TableHead>{t(sources.brands, "Brands")}</TableHead>
            <TableHead>{t(sources.origin, "Origin")}</TableHead>
            <TableHead>{t(sources.state, "State")}</TableHead>
            <TableHead>kitstart</TableHead>
            <TableHead align="end">{t(connected.lastIngest, "Last event")}</TableHead>
            <TableHead align="end">{t(connected.lastRead, "Last data read")}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {sites.map((s) => (
            <Row key={s.keyId} site={s} />
          ))}
        </TableBody>
      </Table>
    </TableCard>
  );
}

function Row({ site }: { site: ConnectedSite }) {
  const t = useT();
  const locale = useLocale();
  const seen = (at: string | null | undefined) => (at === undefined ? t(connected.unknown, "unknown") : at === null ? t(connected.never, "never") : formatDateTime(at, locale));
  const readsTitle = site.reads.map((r) => `${r.brand} ${r.endpoint}: ${formatDateTime(r.at, locale)}`).join("\n");
  return (
    <TableRow>
      <TableCell className="font-mono text-xs">{site.keyId}</TableCell>
      <TableCell className="text-ink-mid">{site.brands.join(", ")}</TableCell>
      <TableCell className="font-mono text-xs">{site.origin ?? "—"}</TableCell>
      <TableCell>
        <Report site={site} />
      </TableCell>
      <TableCell className="tabular-nums text-ink-soft">{site.report.state === "reported" ? site.report.report.kitstart : "—"}</TableCell>
      <TableCell align="end" className="text-ink-soft">{seen(site.lastIngest)}</TableCell>
      <TableCell align="end" className="text-ink-soft" title={readsTitle || undefined}>
        {seen(site.lastRead)}
      </TableCell>
    </TableRow>
  );
}

function Report({ site }: { site: ConnectedSite }) {
  const t = useT();
  const { report } = site;
  if (report.state === "no_origin") return <Badge tone="neutral">{t(connected.noOrigin, "No origin set")}</Badge>;
  if (report.state === "failed")
    return (
      <Badge tone="error" title={report.detail}>
        {t(connected.failed, "No report")}
      </Badge>
    );
  const { places, pricing, experiments } = report.report.sources;
  return (
    <div className="flex flex-wrap gap-1">
      {Object.entries(places).map(([slug, s]) => (
        <State key={slug} label={slug} state={s} />
      ))}
      <State label={t(connected.pricing, "pricing")} state={pricing} />
      <State label={t(connected.experiments, "experiments")} state={experiments} />
    </div>
  );
}

const STATE_NAME = {
  unset: (t) => t(connected.state.unset, "not configured"),
  live: (t) => t(connected.state.live, "live"),
  empty: (t) => t(connected.state.empty, "empty"),
  withdrawn: (t) => t(connected.state.withdrawn, "withdrawn"),
  down: (t) => t(connected.state.down, "down"),
} satisfies Record<SourceState["state"], (t: T) => string>;

function State({ label, state }: { label: string; state: SourceState }) {
  const t = useT();
  return (
    <Badge tone={STATE_TONE[state.state]} title={state.state === "down" ? state.detail : undefined}>
      {label}: {STATE_NAME[state.state](t)}
    </Badge>
  );
}
