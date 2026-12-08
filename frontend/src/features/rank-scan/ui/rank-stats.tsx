"use client";

import { useResource } from "@evinvest/api/react";
import { Skeleton, cn } from "@evinvest/uikit";

import { api } from "@/shared/api";
import type { LogDto } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { ErrorState } from "@/shared/ui/error-state";

import { scanKeys, useScans } from "../model/scan";

const DAY = 24 * 3600 * 1000;
const W = 560;
const H = 120;

/**
 * Its rank over the period, from the scans of the setup it was scanned with most in it (only one setup's scans compare):
 * ATRP and ARP on an inverted axis (rank 1 on top, so up is better), SoLV beside; its profile's edits and state moves as
 * marks across both, cause next to effect. The tiles are the latest against the latest before the period.
 */
export function RankStats({ gmb, days, now }: { gmb: number; days: number; now: number }) {
  const t = useT();
  const scans = useScans(gmb);
  const log = useResource(api, "/gmbs/{id}/log", { params: { path: { id: gmb } } });
  if (scans.status === "loading") return <Skeleton className="h-40" />;
  if (scans.status === "error") return <ErrorState failure={scans.failure} onRetry={scans.reload} />;
  const since = now - days * DAY;
  const scored = scans.data.scans.filter((s) => s.figures !== null && s.figures.answered > 0);
  const inPeriod = scored.filter((s) => Date.parse(s.started_at) >= since);
  const counts = new Map<string, number>();
  for (const s of inPeriod) counts.set(s.setup_id, (counts.get(s.setup_id) ?? 0) + 1);
  const setup = [...counts].toSorted((a, b) => b[1] - a[1])[0]?.[0] ?? null;
  if (setup === null) return <section className="rounded-panel border border-border p-3 text-sm text-ink-soft">{t(scanKeys.stats.none, "No rank scan in this period: the Ranking tab runs one.")}</section>;
  const series = inPeriod.filter((s) => s.setup_id === setup).toSorted((a, b) => Date.parse(a.started_at) - Date.parse(b.started_at));
  const before = scored.filter((s) => s.setup_id === setup && Date.parse(s.started_at) < since)[0] ?? null;
  const last = series.at(-1)!;
  const depth = last.setup.depth;
  const marks =
    log.status === "ok"
      ? (log.data as LogDto).events.flatMap((e) =>
          (e.kind === "edited" || e.kind === "state") && Date.parse(e.at) >= since ? [{ at: Date.parse(e.at), what: e.kind === "edited" ? t(scanKeys.stats.edited, "profile edited") : t(scanKeys.stats.moved, "{from} → {to}", { from: e.from, to: e.to }) }] : [],
        )
      : [];
  const x = (at: number) => ((at - since) / (now - since)) * W;
  const yRank = (r: number) => ((r - 1) / depth) * (H - 8) + 4;
  const ySolv = (v: number) => H - 4 - (v / 100) * (H - 8);
  const line = (vals: (number | null)[], y: (v: number) => number) =>
    series
      .flatMap((s, i) => (vals[i] === null ? [] : [`${x(Date.parse(s.started_at)).toFixed(1)},${y(vals[i]!).toFixed(1)}`]))
      .join(" ");
  const shape = last.setup.shape.kind === "square" ? `${last.setup.shape.side}×${last.setup.shape.side}` : `◎${last.setup.shape.rings}`;
  const tile = (name: string, now: number | null, was: number | null, higherBetter: boolean, fmt: (v: number) => string) => {
    const d = now === null || was === null ? null : now - was;
    return (
      <div className="flex flex-col gap-1 rounded-lg border border-border p-3">
        <p className="text-xs text-ink-soft">{name}</p>
        <p className="flex items-baseline gap-2 text-2xl text-ink tabular-nums">
          {now === null ? "–" : fmt(now)}
          {d !== null && Math.abs(d) >= 0.05 && <span className={cn("text-xs", (higherBetter ? d > 0 : d < 0) ? "text-positive" : "text-accent-error")}>{`${d > 0 ? "+" : "−"}${Math.abs(d).toFixed(1)}`}</span>}
        </p>
      </div>
    );
  };
  return (
    <section className="flex flex-col gap-3 rounded-panel border border-border p-3">
      <h3 className="flex items-baseline gap-2 text-sm font-semibold text-ink">
        {t(scanKeys.stats, "Ranking")}
        <span className="text-xs font-normal text-ink-soft">{t(scanKeys.stats.setup, "{terms} · {grid} · read to {depth}", { terms: last.setup.terms.join(", "), grid: shape, depth })}</span>
      </h3>
      <div className="grid grid-cols-3 gap-3">
        {tile("ATRP", last.figures!.atrp, before?.figures?.atrp ?? null, false, (v) => v.toFixed(1))}
        {tile(`ARP · ${last.figures!.found}/${last.figures!.answered}`, last.figures!.arp, before?.figures?.arp ?? null, false, (v) => v.toFixed(1))}
        {tile("SoLV", last.figures!.solv, before?.figures?.solv ?? null, true, (v) => `${Math.round(v)}%`)}
      </div>
      <Chart width={W} height={H} label={t(scanKeys.stats.ranks, "ATRP and ARP, rank 1 on top: up is better")} marks={marks.map((m) => ({ x: x(m.at), what: m.what }))}>
        <polyline points={line(series.map((s) => s.figures!.atrp), yRank)} fill="none" className="stroke-accent-info" strokeWidth={2} />
        <polyline points={line(series.map((s) => s.figures!.arp), yRank)} fill="none" className="stroke-positive" strokeWidth={2} strokeDasharray="4 3" />
      </Chart>
      <Chart width={W} height={H} label={t(scanKeys.stats.solv, "SoLV, the share of points in the top 3")} marks={marks.map((m) => ({ x: x(m.at), what: m.what }))}>
        <polyline points={line(series.map((s) => s.figures!.solv), ySolv)} fill="none" className="stroke-accent-warn" strokeWidth={2} />
      </Chart>
    </section>
  );
}

function Chart({ width, height, label, marks, children }: { width: number; height: number; label: string; marks: { x: number; what: string }[]; children: React.ReactNode }) {
  return (
    <figure className="flex flex-col gap-1">
      <svg viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" className="h-28 w-full [&_*]:[vector-effect:non-scaling-stroke]" role="img" aria-label={label}>
        <rect x={0} y={0} width={width} height={height} className="fill-none stroke-border" />
        {marks.map((m, i) => (
          <line key={i} x1={m.x} x2={m.x} y1={0} y2={height} className="stroke-ink-soft" strokeDasharray="2 3">
            <title>{m.what}</title>
          </line>
        ))}
        {children}
      </svg>
      <figcaption className="text-xs text-ink-soft">{label}</figcaption>
    </figure>
  );
}
