"use client";

import { ChevronRight } from "lucide-react";

import { alerts as keys, clock, quietOf, useAlerts } from "@/entities/alerts";
import { useT } from "@/shared/i18n";
import { ViewLink } from "@/shared/lib/location";

/** The way to the rules, hours and destinations, with what is set of them now. */
export function AlertSettingsEntry() {
  const t = useT();
  const alerts = useAlerts();
  let summary: string | null = null;
  if (alerts.status === "ok") {
    const quiet = alerts.data.hours === null ? null : quietOf(alerts.data.hours);
    const changed = alerts.data.rules.filter((r) => r.tier !== null).length;
    const hours = quiet === null ? t(keys.quiet.none, "No quiet hours") : t(keys.quiet.range, "Quiet {from} to {to}", { from: clock(quiet[0]), to: clock(quiet[1]) });
    const rules = changed === 0 ? t(keys.rules.usual, "each at its usual tier") : t(keys.rules.changed, "{n} changed", { n: changed });
    summary = `${hours} · ${rules}`;
  }
  return (
    <ViewLink
      to={{ view: "alert_settings", params: {} }}
      className="flex w-full items-center gap-3 rounded-lg border border-border bg-card px-4 py-3 text-left no-underline outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium text-ink">{t(keys.settings.open, "Rules, quiet hours and destinations")}</span>
        {summary !== null && <span className="block text-xs text-ink-soft">{summary}</span>}
      </span>
      <ChevronRight aria-hidden className="size-4 text-ink-soft" />
    </ViewLink>
  );
}
