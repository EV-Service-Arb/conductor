"use client";

import { useSyncExternalStore } from "react";
import { PANEL } from "@config";

import { useTokens } from "@/entities/tokens";
import { SIGN_IN_PATH, csrfCookieName } from "@/shared/api";
import type { PATHS } from "@/shared/api/paths";
import { VIEWS } from "@/shared/api/views";
import { useT, reviewArchive } from "@/shared/i18n";
import { RemoteElement } from "@/shared/mfe";

const never = () => () => {};
const GRAFANA: (typeof PATHS)[number] = "/grafana";

/** review_archive's dashboard, its API and bundle forwarded by the panel (docs/ARCHITECTURE.md, Forward). */
export function ReviewArchiveView() {
  const t = useT();
  const csrf = useSyncExternalStore(never, csrfCookieName, () => null);
  const held = useTokens();
  if (csrf === null || held.status === "loading") return null;
  // what a walk's steps cost here, which the element shows a scan's cost in; without, in steps
  const walkPrices = held.status === "ok" ? { "walk-prices": JSON.stringify(Object.fromEntries(Object.entries(held.data.prices).filter(([item]) => item.startsWith("walk.")))) } : {};
  return (
    <RemoteElement
      className="h-full"
      tag="mfe-review-archive-dashboard"
      scriptUrl="/mfe/review_archive/mfe-review-archive-dashboard.js"
      attributes={{ api: "/api/review_archive", "sign-in": SIGN_IN_PATH, "csrf-cookie": csrf, base: VIEWS.views.review_archive.path, grafana: `${GRAFANA}/`, ui: PANEL.reviewArchiveUi, ...walkPrices }}
      fallback={<p className="p-6 text-muted-foreground">{t(reviewArchive.loading, "Loading the review archive…")}</p>}
    />
  );
}
