import type { AlertChannel, AlertChannels, Method } from "@/shared/api/schema";

/** `all` as a press on `method`'s switch should leave it, before concierge answers. */
export const switched = (all: AlertChannels, method: Method, enabled: boolean): AlertChannels => ({
  ...all,
  channels: all.channels.map((c) => (c.method === method ? { ...c, enabled } : c)),
});

/** Whether alerts go out by it: SA's switch and the whole account's both on. */
export const live = (channel: AlertChannel): boolean => channel.enabled && channel.account_enabled;
