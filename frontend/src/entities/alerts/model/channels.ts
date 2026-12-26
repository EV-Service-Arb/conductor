import type { AlertChannel, AlertChannels, Method } from "@/shared/api/schema";

/** Whether alerts go out by it: SA's switch and the whole account's both on. */
export const live = (channel: AlertChannel): boolean => channel.enabled && channel.account_enabled;

/** Whose switch keeps `method`'s destinations from receiving; null while they receive, or it has no switch. */
export function offBy(all: AlertChannels, method: Method): "account" | "product" | null {
  const channel = all.offered ? all.channels.find((c) => c.method === method) : undefined;
  if (channel === undefined || live(channel)) return null;
  return channel.account_enabled ? "product" : "account";
}
