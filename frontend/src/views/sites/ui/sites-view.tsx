"use client";

import { useEffect } from "react";

import { seesSites, useMe } from "@/entities/session";
import { RequestAccess } from "@/features/request-access";
import { SitesElement } from "@/features/sites-element";
import { href } from "@evinvest/views";

import { Refused, api } from "@/shared/api";
import { VIEWS } from "@/shared/api/views";
import { type T, useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { sites } from "../model/i18n";

const REVIEW_REQUEST_EVENT = "sa:review-request";
const REVIEW_EVENT = "sa:review";
const NOT_FOLLOWED_YET = [1000, 2000, 4000, 8000]; // a just-done job is a 404 until the conductor's next pull of sites' jobs, every ~2 s

/** `/sites/*`: the element routes its views under `base`; sites refuses its API to whoever holds neither section. */
export function SitesView() {
  const t = useT();
  const me = useMe();
  useEffect(() => answerReviewRequests(t), [t]);
  if (!seesSites(me)) return <RequestAccess need="sa:operator" continueTo={href(VIEWS, { view: "sites", params: { below: "" } })} />;
  return <SitesElement tag="mfe-sites-panel" className="h-full" fallback={<p className="p-6 text-muted-foreground">{t(sites.loading, "Loading the sites…")}</p>} />;
}

/** The element's `sa:review-request {brand, lead}`, answered `sa:review {brand, lead, url}` as the signed-in user (sites' frontend/README.md). */
function answerReviewRequests(t: T): () => void {
  const ask = async (detail: unknown) => {
    const d = typeof detail === "object" && detail !== null ? (detail as Record<string, unknown>) : null;
    if (d === null || typeof d.brand !== "string" || typeof d.lead !== "string") throw new Error(`${REVIEW_REQUEST_EVENT}: ${JSON.stringify(detail)} is not { brand, lead }`);
    const { brand, lead } = d;
    const tell = (url: string | null) => window.dispatchEvent(new CustomEvent(REVIEW_EVENT, { detail: { brand, lead, url } }));
    for (const wait of [...NOT_FOLLOWED_YET, null]) {
      const answer = await api.GET("/jobs/{brand}/{lead}/review", { params: { path: { brand, lead } } });
      if (answer.error === undefined) return tell(answer.data.url);
      if (answer.error.code !== "not_found") return notifyFailure(new Refused(answer.error), t);
      if (wait === null) return tell(null);
      await new Promise((r) => setTimeout(r, wait));
    }
  };
  const listen = (e: Event) => void ask((e as CustomEvent<unknown>).detail);
  window.addEventListener(REVIEW_REQUEST_EVENT, listen);
  return () => window.removeEventListener(REVIEW_REQUEST_EVENT, listen);
}
