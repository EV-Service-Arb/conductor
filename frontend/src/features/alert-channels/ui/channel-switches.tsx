"use client";

import { CONCIERGE_ORIGIN } from "@evinvest/concierge";
import { Skeleton, Switch } from "@evinvest/uikit";
import { ExternalLink } from "lucide-react";
import { useId } from "react";

import { METHOD_ICON, METHOD_NAME, alerts as keys } from "@/entities/alerts";
import { useMe } from "@/entities/session";
import { api } from "@/shared/api";
import type { AlertChannel } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { ErrorState } from "@/shared/ui/error-state";

import { live } from "../model/channels";
import type { ChannelsState } from "../model/use-alert-channels";

const PLATFORM_SETTINGS = `${CONCIERGE_ORIGIN}/account?section=notifications`;

/** Whole channels on or off for SA; nothing while the platform offers no switches. */
export function ChannelSwitches({ heading: Title, state: { read, shown, busy, set } }: { heading: "h2" | "h3"; state: ChannelsState }) {
  const t = useT();
  const me = useMe();
  if (read.status === "error") return <ErrorState failure={read.failure} onRetry={read.reload} />;
  if (shown === null) return <Skeleton className="h-32 w-full" />;
  if (!shown.offered) return null;
  const may = me.acting === null && api.mayCall("put", "/alerts/channels/{method}", me.permissions);
  return (
    <section className="space-y-3">
      <div className="flex flex-wrap items-baseline gap-x-3">
        <Title className="text-base font-semibold text-ink">{t(keys.channels, "Channels")}</Title>
        <p className="text-sm text-ink-soft">{me.acting === null ? t(keys.channels.what, "What SA may send to at all.") : t(keys.channels.theirs, "Only they can switch these.")}</p>
      </div>
      <ul className="divide-y divide-border rounded-lg border border-border bg-card">
        {shown.channels.map((c) => (
          <Channel key={c.method} channel={c} disabled={!may} busy={busy} onChange={(on) => void set(c.method, on)} />
        ))}
      </ul>
    </section>
  );
}

function Channel({ channel, disabled, busy, onChange }: { channel: AlertChannel; disabled: boolean; busy: boolean; onChange: (on: boolean) => void }) {
  const t = useT();
  const id = useId();
  const note = useId();
  const Icon = METHOD_ICON[channel.method];
  return (
    <li className="flex items-center gap-3 px-4 py-3">
      <Icon className="size-4 shrink-0 text-ink-soft" />
      <div className="min-w-0 flex-1">
        <label htmlFor={id} className="block text-sm font-medium text-ink">
          {METHOD_NAME[channel.method](t)}
        </label>
        <div id={note} className="text-xs text-ink-soft">
          {!channel.account_enabled ? (
            <>
              <p>{t(keys.channels.accountOff, "Off for your whole account on the platform. Alerts are not sent here; they stay in your SA inbox.")}</p>
              <a href={PLATFORM_SETTINGS} target="_blank" rel="noopener noreferrer" className="inline-flex items-center gap-1 text-ink underline">
                {t(keys.channels.platform, "Platform settings")}
                <ExternalLink aria-hidden className="size-3" />
              </a>
            </>
          ) : (
            !channel.enabled && <p>{t(keys.channels.off, "Off: alerts are not sent here. They stay in your SA inbox.")}</p>
          )}
        </div>
      </div>
      {/* a press being written is not `disabled`: that would drop the keyboard's focus; the write itself ignores a second one */}
      <Switch id={id} aria-describedby={note} aria-busy={busy} aria-disabled={busy || undefined} className="aria-disabled:opacity-50" checked={live(channel)} disabled={disabled || !channel.account_enabled} onCheckedChange={onChange} />
    </li>
  );
}
