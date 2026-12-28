import type { AlertChannels, Alerts, Destination } from "@/shared/api/schema";

import { offBy } from "./channels";

/** Those an alert can get to now: not dead, nor on a switched-off channel. Switches not known (null) mute none. */
const receiving = (a: Alerts, channels: AlertChannels | null): Destination[] => a.destinations.filter((d) => d.dead === null && (channels === null || offBy(channels, d.method) === null));

/** Whether an urgent alert reaches the caller nowhere but in the panel. */
export function unreached(a: Alerts, channels: AlertChannels | null): boolean {
  return a.methods.length > 0 && !receiving(a, channels).some((d) => d.cadences.urgent !== "off");
}

/** Whether none reaches them at once: the ones they have wait. */
export function late(a: Alerts, channels: AlertChannels | null): boolean {
  return !unreached(a, channels) && a.methods.length > 0 && !receiving(a, channels).some((d) => d.cadences.urgent === "now");
}
