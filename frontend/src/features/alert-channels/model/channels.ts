import type { AlertChannel, AlertChannels, Method } from "@/shared/api/schema";

/** `all` as a press on `method`'s switch should leave it, before concierge answers. */
export const switched = (all: AlertChannels, method: Method, enabled: boolean): AlertChannels => ({
  ...all,
  channels: all.channels.map((c) => (c.method === method ? { ...c, enabled } : c)),
});

/** Whether alerts go out by it: SA's switch and the whole account's both on. */
export const live = (channel: AlertChannel): boolean => channel.enabled && channel.account_enabled;

/** Whose switch keeps `method`'s destinations from receiving; null while they receive, or it has no switch. */
export function offBy(all: AlertChannels, method: Method): "account" | "product" | null {
  const channel = all.offered ? all.channels.find((c) => c.method === method) : undefined;
  if (channel === undefined || live(channel)) return null;
  return channel.account_enabled ? "product" : "account";
}
