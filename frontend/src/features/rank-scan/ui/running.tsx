"use client";

import { StatusItem } from "@evinvest/uikit";

import { useT } from "@/shared/i18n";
import { ViewLink } from "@/shared/lib/location";

import { scanKeys, useScansUnderWay } from "../model/scan";

/** The caller's rank scans under way, each a status of the hotbar by its GBP's name: two never read alike. */
export function RunningScans() {
  const t = useT();
  const scans = useScansUnderWay();
  if (scans.status !== "ok") return null;
  return scans.data.scans.map(({ scan, gmb }) => (
    <ViewLink key={scan.id} to={{ view: "home", params: { gmb: scan.gmb_id, tab: "ranking" } }} className="rounded outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring">
      <StatusItem tone="neutral">{t(scanKeys.status, "Rank scan · {gmb} {n}/{of} · {spent} tokens", { gmb, n: scan.cells, of: scan.of, spent: scan.spent })}</StatusItem>
    </ViewLink>
  ));
}
