"use client";

import { Badge, Table, TableBody, TableCard, TableCell, TableHead, TableHeader, TableRow, cn } from "@evinvest/uikit";

import { sourceKindLabel, sources as sourcesKeys } from "@/entities/source";
import type { SourceKey } from "@/shared/api/schema";
import { RevokeButton } from "@/features/manage-sources";
import { useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";

/**
 * The keys in one card: a table from `md` up, stacked rows on a phone — a
 * sideways-scrolling table there hides the date and the revoke action, the one
 * thing an admin opens this list for.
 */
export function SourcesTable({ sources, onRevoked }: { sources: SourceKey[]; onRevoked: () => void }) {
  const isDesktop = useMediaQuery(DESKTOP_QUERY);
  return (
    <TableCard>{isDesktop ? <Wide sources={sources} onRevoked={onRevoked} /> : <Narrow sources={sources} onRevoked={onRevoked} />}</TableCard>
  );
}

function State({ source, onRevoked }: { source: SourceKey; onRevoked: () => void }) {
  const t = useT();
  const locale = useLocale();
  if (source.revoked_at) return <Badge tone="neutral">{t(sourcesKeys.revoked, "Revoked {at}", { at: formatDateTime(source.revoked_at, locale) })}</Badge>;
  return <RevokeButton keyId={source.key_id} onRevoked={onRevoked} />;
}

function Wide({ sources, onRevoked }: { sources: SourceKey[]; onRevoked: () => void }) {
  const t = useT();
  const locale = useLocale();
  return (
    <Table variant="card">
      <TableHeader>
        <TableRow>
          <TableHead>{t(sourcesKeys.keyId, "Key id")}</TableHead>
          <TableHead>{t(sourcesKeys.kind, "Kind")}</TableHead>
          <TableHead>{t(sourcesKeys.brands, "Brands")}</TableHead>
          <TableHead align="end">{t(sourcesKeys.created, "Added")}</TableHead>
          <TableHead>
            <span className="sr-only">{t(sourcesKeys.state, "State")}</span>
          </TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {sources.map((s) => (
          <TableRow key={s.key_id} className={cn(s.revoked_at && "text-ink-soft")}>
            <TableCell className="font-mono text-xs">{s.key_id}</TableCell>
            <TableCell>{sourceKindLabel(s.kind, t)}</TableCell>
            <TableCell className="text-ink-mid">{s.brands.join(", ")}</TableCell>
            <TableCell align="end" className="text-ink-soft">{formatDateTime(s.created_at, locale)}</TableCell>
            <TableCell align="end">
              <State source={s} onRevoked={onRevoked} />
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}

function Narrow({ sources, onRevoked }: { sources: SourceKey[]; onRevoked: () => void }) {
  const t = useT();
  const locale = useLocale();
  return (
    <ul className="divide-y divide-border">
      {sources.map((s) => (
        <li key={s.key_id} className={cn("flex items-start justify-between gap-3 px-4 py-3", s.revoked_at && "text-ink-soft")}>
          <div className="flex min-w-0 flex-col gap-0.5">
            <span className="truncate font-mono text-xs">{s.key_id}</span>
            <span className="text-sm text-ink-mid">
              {sourceKindLabel(s.kind, t)} · {s.brands.join(", ")}
            </span>
            <span className="text-xs tabular-nums text-ink-soft">{formatDateTime(s.created_at, locale)}</span>
          </div>
          <div className="shrink-0">
            <State source={s} onRevoked={onRevoked} />
          </div>
        </li>
      ))}
    </ul>
  );
}
