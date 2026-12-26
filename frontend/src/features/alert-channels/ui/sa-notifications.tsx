"use client";

import { alerts as keys, useChannels } from "@/entities/alerts";
import { useT } from "@/shared/i18n";

import { useAlertChannels } from "../model/use-alert-channels";
import { AlertSettingsEntry } from "./alert-settings-entry";
import { ChannelSwitches } from "./channel-switches";

/** SA's section of the platform's notification settings: it replaces concierge's generated one, so it brings its own heading. */
export function SaNotifications() {
  const t = useT();
  const channels = useAlertChannels(useChannels().reload);
  return (
    <div className="flex flex-col gap-3">
      <h2 className="text-lg font-semibold text-ink">{t(keys.section, "Service-Arb")}</h2>
      <ChannelSwitches heading="h3" state={channels} />
      <AlertSettingsEntry />
    </div>
  );
}
