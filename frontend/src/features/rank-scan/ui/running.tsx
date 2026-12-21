"use client";

import { Button, StatusItem, useSection } from "@evinvest/uikit";

import { usd } from "@/entities/tokens";
import { useT } from "@/shared/i18n";
import { ViewLink, go } from "@/shared/lib/location";
import { notifyFailure } from "@/shared/ui/notify";

import { usePins } from "../model/pins";

import { scanKeys, startScan, useScansUnderWay } from "../model/scan";

/**
 * The caller's rank scans under way, each a status of the hotbar by its GBP's name (two never read alike); a batch's
 * as one, by its title: how many of its scans are under way, what they spent of what they were quoted.
 */
export function RunningScans() {
  const t = useT();
  const scans = useScansUnderWay();
  if (scans.status !== "ok") return null;
  const alone = scans.data.scans.filter((x) => x.scan.batch === null);
  const batches = new Map<number, typeof alone>();
  for (const x of scans.data.scans) if (x.scan.batch !== null) batches.set(x.scan.batch, [...(batches.get(x.scan.batch) ?? []), x]);
  return (
    <>
      {alone.map(({ scan, gmb, quoted }) => (
        <Button key={scan.id} asChild variant="link" size="xs">
          <ViewLink to={{ view: "home", params: { gmb: scan.gmb_id!, tab: "ranking" } }}>
            <StatusItem tone="neutral">{t(scanKeys.status, "Rank scan · {gmb} {n}/{of} · {spent} of {quoted}", { gmb, n: scan.cells, of: scan.of, spent: usd(scan.spent), quoted: usd(quoted) })}</StatusItem>
          </ViewLink>
        </Button>
      ))}
      {[...batches].map(([batch, of]) => (
        <Button key={`b${batch}`} asChild variant="link" size="xs">
          <ViewLink to={{ view: "home", params: { scans: `b${batch}` } }}>
            <StatusItem tone="neutral">
              {t(scanKeys.status.batch, "Rank scans · {title} · {n} under way · {spent} of {quoted}", {
                title: of[0]!.batch!,
                n: of.length,
                spent: usd(of.reduce((a, x) => a + x.scan.spent, 0)),
                quoted: usd(of.reduce((a, x) => a + x.quoted, 0)),
              })}
            </StatusItem>
          </ViewLink>
        </Button>
      ))}
    </>
  );
}

/** The caller's pinned setups and scans under way, in the page's search. */
export function FindScans() {
  const t = useT();
  const pins = usePins();
  const scans = useScansUnderWay();
  useSection(
    { id: "scan-pins", title: t(scanKeys.find.pins, "Pinned rank scans"), prefix: "pin", verb: t(scanKeys.find.run, "Run") },
    pins.map((p) => ({
      id: `${p.gmb}:${JSON.stringify(p.setup)}`,
      title: t(scanKeys.pin.label, "Scan {terms} · {name}", { terms: p.setup.terms.join(", "), name: p.name }),
      keywords: [p.name, ...p.setup.terms],
      run: () => void startScan(p.gmb, p.setup, p.via).catch((e: unknown) => notifyFailure(e, t)),
    })),
  );
  useSection(
    { id: "scans-under-way", title: t(scanKeys.find.running, "Rank scans under way"), prefix: "scan", verb: t(scanKeys.find.open, "Open") },
    (scans.status === "ok" ? scans.data.scans : []).map(({ scan, gmb }) => ({
      id: String(scan.id),
      title: t(scanKeys.status.short, "Rank scan · {gmb} {n}/{of}", { gmb, n: scan.cells, of: scan.of }),
      keywords: scan.setup.terms,
      run: () => go(scan.gmb_id === null ? { view: "home", params: { scans: `b${scan.batch}` } } : { view: "home", params: { gmb: scan.gmb_id, tab: "ranking", scan: scan.id } }),
    })),
  );
  return null;
}
