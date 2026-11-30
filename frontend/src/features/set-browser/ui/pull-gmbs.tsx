"use client";

import { Button, toast } from "@evinvest/uikit";
import { ArrowDownToLine, LoaderCircle } from "lucide-react";
import { useState } from "react";

import { browser as browserKeys, openWindow } from "@/entities/gmb";
import { api, ok } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

/**
 * Pulls the GBPs Google Business Profile lists under the gmail that the app lacks, read in the gmail's own antidetect
 * environment; without one set up, its Connections open on it.
 */
export function PullGmbs({ gmail, ready, labeled = false, onPulled }: { gmail: number; ready: boolean; labeled?: boolean; onPulled: () => void }) {
  const t = useT();
  const button = useButtonSize();
  const [busy, setBusy] = useState(false);
  const label = ready ? t(browserKeys.pull, "Pull its GBPs from Google") : t(browserKeys.pull.unready, "Pull its GBPs: set up its antidetect environment first");
  const pull = async () => {
    if (!ready) return openWindow({ kind: "account", gmail, tab: "connections", connection: "browser" });
    setBusy(true);
    try {
      const pulled = await ok(api.POST("/gmails/{id}/browser/pull", { params: { path: { id: gmail } } }));
      const said = t(browserKeys.pulled, "{added} GBPs pulled, {present} here already", { added: pulled.added.length, present: pulled.present.length });
      if (pulled.left.length === 0) toast.positive(said);
      else toast.error(said, { description: pulled.left.map((l) => `${l.name}: ${l.why}`).join("\n") });
      onPulled();
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Button variant={labeled ? "outline" : "ghost"} size={button("sm")} icon={!labeled} aria-label={label} title={labeled ? undefined : label} disabled={busy} onClick={() => void pull()}>
      {busy ? <LoaderCircle aria-hidden className="animate-spin" /> : <ArrowDownToLine aria-hidden />}
      {labeled && t(browserKeys.pull.short, "Pull GBPs")}
    </Button>
  );
}
