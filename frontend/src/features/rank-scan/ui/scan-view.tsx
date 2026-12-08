"use client";

import { Button, Skeleton, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { useEffect, useState } from "react";

import type { RankScan } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import type { Figures, ScanRead } from "@/shared/placement_overlay/placement_overlay";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

import { type Mark, drawScan, pointsOf, readOf, resumeScan, scanKeys, stopScan, useScanRead } from "../model/scan";

/** Scan `id` as it reads: its marks on the map for the term picked, filling as its points answer; its figures; stopped or resumed. */
export function ScanView({ id }: { id: number }) {
  const t = useT();
  const button = useButtonSize();
  const read = useScanRead(id);
  const [code, setCode] = useState<ScanRead | null>(null);
  const [term, setTerm] = useState(0);
  const [selected, setSelected] = useState<number | null>(null);
  const data = read.status === "ok" ? read.data : null;
  const key = data === null ? "" : `${data.scan.cells} ${data.scan.state}`;
  useEffect(() => {
    if (data === null) return;
    let live = true;
    readOf(data.read).then(
      (r) => live && setCode(r),
      (e: unknown) => live && notifyFailure(e, t),
    );
    return () => {
      live = false;
    };
    // `key` is what changes as it runs
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, id]);

  const target = data?.read.setup.target?.place_id ?? null;
  useEffect(() => {
    if (data === null || code === null || target === null) return;
    const s = data.read.setup;
    const ranks = code.ranks(target, term);
    const refused = new Set(data.refused.filter((r) => r.term === term).map((r) => r.point));
    const off = new Set(s.off);
    const marks: Mark[] = ranks.map((r, i) => (off.has(i) ? "off" : refused.has(i) ? "refused" : r === null ? "lacking" : { rank: r }));
    let live = true;
    void pointsOf(s).then(({ points }) => live && drawScan({ kind: "read", points, marks, depth: s.depth, numbers: true, selected, select: setSelected }));
    return () => {
      live = false;
    };
  }, [data, code, term, selected, target]);
  useEffect(() => () => drawScan(null), []);

  if (read.status === "loading") return <Skeleton className="h-24" />;
  if (read.status === "error") return <ErrorState failure={read.failure} onRetry={read.reload} />;
  const { scan } = read.data;
  const s = read.data.read.setup;
  const all = s.terms.map((_, i) => i);
  const fig = code === null || target === null ? null : code.figures(target, Uint32Array.from(all));
  const one = (v: number | null | undefined) => (v === null || v === undefined ? "–" : v.toFixed(1));

  return (
    <div className="flex flex-col gap-3">
      <State scan={scan} button={button} />
      {s.terms.length > 1 && (
        <ToggleGroup type="single" variant="outline" size="sm" value={String(term)} onValueChange={(v) => v !== "" && setTerm(Number(v))} aria-label={t(scanKeys.term, "The term the map reads")}>
          {s.terms.map((x, i) => (
            <ToggleGroupItem key={x} value={String(i)}>
              {x}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      )}
      {fig !== null && <Tiles fig={fig as Figures} depth={s.depth} one={one} />}
      <p className="text-xs text-ink-soft">{t(scanKeys.source.places, "Places API ordering from each point: it follows the Maps pack, and is not it.")}</p>
    </div>
  );
}

function State({ scan, button }: { scan: RankScan; button: ReturnType<typeof useButtonSize> }) {
  const t = useT();
  const running = scan.state === "queued" || scan.state === "running";
  const short = scan.state === "partial" || scan.state === "cancelled" || scan.state === "failed";
  return (
    <div className="flex flex-wrap items-center gap-2 text-sm">
      <span className={cn("rounded px-2 py-0.5 text-xs", running ? "bg-accent-info/20" : short ? "bg-accent-warn/20" : "bg-positive/20")}>{t(scanKeys.state[scan.state], scan.state)}</span>
      <span className="tabular-nums text-ink-soft">{t(scanKeys.progress, "{n} of {of} answered · {spent} tokens", { n: scan.cells, of: scan.of, spent: scan.spent })}</span>
      {scan.why !== null && <span className="text-xs text-ink-soft">{scan.why}</span>}
      {running && (
        <Button variant="outline" size={button("xs")} onClick={() => void stopScan(scan.id).catch((e: unknown) => notifyFailure(e, t))}>
          {t(scanKeys.stop, "Stop")}
        </Button>
      )}
      {short && (
        <Button variant="outline" size={button("xs")} onClick={() => void resumeScan(scan.id).catch((e: unknown) => notifyFailure(e, t))}>
          {t(scanKeys.resume, "Resume: ask what it lacks")}
        </Button>
      )}
    </div>
  );
}

/** ATRP first: ARP alone hides the misses, so it never stands without where it was found. */
function Tiles({ fig, depth, one }: { fig: Figures; depth: number; one: (v: number | null | undefined) => string }) {
  const t = useT();
  const tile = "flex flex-col gap-0.5 rounded-lg border border-border px-3 py-2";
  return (
    <div className="grid grid-cols-3 gap-2">
      <div className={tile} title={t(scanKeys.atrp.what, "Average rank over every point answered, a miss counted as {past}", { past: depth + 1 })}>
        <span className="text-xs text-ink-soft">ATRP</span>
        <span className="text-xl tabular-nums text-ink">{fig.answered === 0 ? "–" : fig.found === 0 ? `${depth}+` : one(fig.atrp)}</span>
      </div>
      <div className={tile} title={t(scanKeys.arp.what, "Average rank over the points it is found at, to {depth}", { depth })}>
        <span className="text-xs text-ink-soft">ARP</span>
        <span className="text-xl tabular-nums text-ink">{one(fig.arp)}</span>
        <span className="text-xs tabular-nums text-ink-soft">{t(scanKeys.found, "found in {n}/{of}", { n: fig.found, of: fig.answered })}</span>
      </div>
      <div className={tile} title={t(scanKeys.solv.what, "Share of the points answered where it is in the top 3")}>
        <span className="text-xs text-ink-soft">SoLV</span>
        <span className="text-xl tabular-nums text-ink">{fig.solv === null || fig.solv === undefined ? "–" : `${Math.round(fig.solv)}%`}</span>
      </div>
    </div>
  );
}
