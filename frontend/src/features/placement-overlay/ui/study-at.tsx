"use client";

import type { ReactNode } from "react";

import type { Area, LatLng } from "@/shared/api/schema";
import { distanceM } from "@/shared/map";

import { useMapView, useStudied } from "../model/placement";
import { Resolve } from "./map-panel";
import { SiteReport } from "./site-report";

/** What the map's study says of point `at`: the trade of the category picked, the area shown if `at` is in it, and there its report of a site named as given. Nothing until read. */
export function StudyAt({ at, children }: { at: LatLng; children: (said: { trade: string | null; area: Area | null; report: ((name: string | null) => ReactNode) | null }) => ReactNode }) {
  const view = useMapView();
  const studied = useStudied(view);
  if (studied.status === "loading") return null;
  // the map's panel says why; the form asks for what it would have said
  if (studied.status === "error") return children({ trade: null, area: null, report: null });
  const { area } = studied;
  const inside = area !== null && distanceM(area.center, at) <= area.radius_m ? area : null;
  return (
    <Resolve view={view} studied={studied}>
      {(picked) => (view.study !== null && picked === null ? null : children({ trade: picked?.trade.id ?? null, area: inside, report: inside === null ? null : (name) => <SiteReport at={at} name={name} /> }))}
    </Resolve>
  );
}
