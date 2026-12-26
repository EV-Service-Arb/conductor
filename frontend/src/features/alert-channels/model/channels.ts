import type { AlertChannels, Method } from "@/shared/api/schema";

/** `all` as a press on `method`'s switch should leave it, before concierge answers. */
export const switched = (all: AlertChannels, method: Method, enabled: boolean): AlertChannels => ({
  ...all,
  channels: all.channels.map((c) => (c.method === method ? { ...c, enabled } : c)),
});

// the bell reads them too, so the reading of a switch is the entity's
export { live, offBy } from "@/entities/alerts";
