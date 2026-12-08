import { useResource } from "@evinvest/api/react";
import { scope } from "@evinvest/i18n";

import { api } from "@/shared/api";

export const premisesKeys = scope("premises");

/** The caller's premises: units on a street a GBP of any trade could sit at. */
export const usePremises = () => useResource(api, "/premises");

/** Great-circle distance, haversine. */
export function metres(a: { lat: number; lng: number }, b: { lat: number; lng: number }): number {
  const rad = Math.PI / 180;
  const h = Math.sin(((b.lat - a.lat) * rad) / 2) ** 2 + Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin(((b.lng - a.lng) * rad) / 2) ** 2;
  return 2 * 6_371_000 * Math.asin(Math.sqrt(h));
}
