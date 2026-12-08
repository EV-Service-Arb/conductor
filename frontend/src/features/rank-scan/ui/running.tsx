"use client";

import { StatusItem, useSection } from "@evinvest/uikit";

import { useT } from "@/shared/i18n";
import { ViewLink, go } from "@/shared/lib/location";
import { notifyFailure } from "@/shared/ui/notify";

import { usePins } from "../model/pins";

import { scanKeys, startScan, useScansUnderWay } from "../model/scan";

/** The caller's rank scans under way, each a status of the hotbar by its GBP's name: two never read alike. */
export function RunningScans() {
  const t = useT();
  const scans = useScansUnderWay();
  if (scans.status !== "ok") return null;
  return scans.data.scans.map(({ scan, gmb, quoted }) => (
    <ViewLink key={scan.id} to={scan.gmb_id === null ? { view: "home", params: { scans: `b${scan.batch}` } } : { view: "home", params: { gmb: scan.gmb_id, tab: "ranking" } }} className="rounded outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring">
      <StatusItem tone="neutral">{t(scanKeys.status, "Rank scan · {gmb} {n}/{of} · {spent} of {quoted} tokens", { gmb, n: scan.cells, of: scan.of, spent: scan.spent, quoted })}</StatusItem>
    </ViewLink>
  ));
}

/** The caller's pinned setups and scans under way, in the page's search. */
export function FindScans() {
  const t = useT();
  const pins = usePins();
  const scans = useScansUnderWay();
  useSection(
    { id: "scan-pins", title: t(scanKeys.find.pins, "Pinned rank scans"), prefix: "scan", verb: t(scanKeys.find.run, "Run") },
    pins.map((p) => ({
      id: `${p.gmb}:${JSON.stringify(p.setup)}`,
      title: t(scanKeys.pin.label, "Scan {terms} · {name}", { terms: p.setup.terms.join(", "), name: p.name }),
      keywords: [p.name, ...p.setup.terms],
      run: () => void startScan(p.gmb, p.setup).catch((e: unknown) => notifyFailure(e, t)),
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
