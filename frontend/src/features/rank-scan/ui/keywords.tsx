"use client";

import { Button } from "@evinvest/uikit";
import { useEffect, useState } from "react";

import { useT } from "@/shared/i18n";
import { useButtonSize } from "@/shared/ui/touch";

import { readOf, scanKeys, useScanRead, kindLabel } from "../model/scan";

/** The categories its rivals hold in the top 3 of its latest scan, most first: free, from what the scan holds. */
export function RivalCategories({ scan, has, keep }: { scan: number; has: (k: string) => boolean; keep: (() => void) | null }) {
  const t = useT();
  const button = useButtonSize();
  const read = useScanRead(scan);
  const [counted, setCounted] = useState<[string, number][] | null>(null);
  const data = read.status === "ok" ? read.data : null;
  useEffect(() => {
    if (data === null) return;
    let live = true;
    void readOf(data.read).then((code) => {
      if (!live) return;
      const rivals = code.rivals(Uint32Array.from(data.read.setup.terms.map((_, i) => i))) as [string, { solv: number | null }][];
      const category = new Map(data.read.places.map((p) => [p.id, kindLabel(p)]));
      const n = new Map<string, number>();
      for (const [id, f] of rivals) {
        const c = category.get(id);
        if (c != null && (f.solv ?? 0) > 0) n.set(c, (n.get(c) ?? 0) + 1);
      }
      setCounted([...n].toSorted((a, b) => b[1] - a[1]).slice(0, 8));
    });
    return () => {
      live = false;
    };
    // the scan's id and its cells name what it reads
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data?.scan.id, data?.scan.cells]);
  const shown = (counted ?? []).filter(([c]) => !has(c));
  if (shown.length === 0) return null;
  return (
    <ul className="flex flex-col divide-y divide-border rounded-panel border border-dashed border-border text-sm">
      {shown.map(([c, n]) => (
        <li key={c} className="flex items-baseline gap-2 px-3 py-1.5" title={t(scanKeys.suggest.rivals, "The category of {n} rivals in a top 3 of its latest scan", { n })}>
          <span className="min-w-0 flex-1 truncate text-ink">{c.toLowerCase()}</span>
          <span className="text-xs text-ink-soft">{t(scanKeys.suggest.rivalsShort, "{n} rivals' category", { n })}</span>
          {keep !== null && (
            <Button variant="ghost" size={button("xs")} onClick={keep}>
              {t(scanKeys.suggest.keep, "Add…")}
            </Button>
          )}
        </li>
      ))}
    </ul>
  );
}
