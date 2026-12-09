"use client";

import type { HotbarAction } from "@evinvest/uikit";
import { Crosshair } from "lucide-react";

import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

import { usePins } from "../model/pins";
import { scanKeys, startScan } from "../model/scan";

/** Each pinned setup as a hotbar action: a press runs it again, at a scan's price. */
export function usePinnedScans(): HotbarAction[] {
  const t = useT();
  const pins = usePins();
  return pins.map((p) => ({
    id: `scan:${p.gmb}:${JSON.stringify(p.setup)}`,
    label: t(scanKeys.pin.label, "Scan {terms} · {name}", { terms: p.setup.terms.join(", "), name: p.name }),
    icon: Crosshair,
    onSelect: () => void startScan(p.gmb, p.setup, p.via).catch((e: unknown) => notifyFailure(e, t)),
  }));
}
