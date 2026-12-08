import { useEffect, useRef, useState } from "react";

import { type Failure, Refused, api, ok } from "@/shared/api";
import type { Category, CategorySettings, Demand, Excluded, Keyword, Tiers } from "@/shared/api/schema";

import type { Tier } from "../ui/google-categories";

/** What Apply would PUT; none while a tier is not weighed yet. */
export function settingsOf(d: { additional: readonly Tier[]; keywords: Keyword[]; excluded: Excluded; demand: Demand | null }): CategorySettings | null {
  const additional = d.additional.flatMap((a) => (a.weight === null ? [] : [{ id: a.google.id, weight: a.weight }]));
  if (additional.length < d.additional.length) return null;
  return { additional, keywords: d.keywords, excluded: d.excluded, demand: d.demand };
}

export type Tiered = { status: "loading" } | { status: "ok"; data: Tiers } | { status: "error"; failure: Failure };

/** How `settings` file what `area` holds of the category, asked again a moment after they last change; none while there is nothing to ask. */
export function useTiers(area: string | null, category: Category, settings: CategorySettings | null): Tiered | null {
  const key = area === null || settings === null ? null : JSON.stringify([area, category.trade.id, category.country, settings]);
  const [got, setGot] = useState<{ area: string; read: Tiered } | null>(null);
  // what `key` is of, as of the render that asks
  const asking = useRef({ area, category, settings });
  useEffect(() => {
    asking.current = { area, category, settings };
  });
  useEffect(() => {
    const { area, category, settings } = asking.current;
    if (key === null || area === null || settings === null) return;
    let live = true;
    const asked = setTimeout(() => {
      ok(api.POST("/placement/tiers", { params: { query: { area, trade: category.trade.id, country: category.country } }, body: settings }))
        .then((data) => live && setGot({ area, read: { status: "ok", data } }))
        .catch((e: unknown) => {
          if (!(e instanceof Refused)) throw e;
          if (live) setGot({ area, read: { status: "error", failure: e.failure } });
        });
    }, 400);
    return () => {
      live = false;
      clearTimeout(asked);
    };
  }, [key]);
  if (key === null) return null;
  // the area's last answer stands while the next one is asked
  return got !== null && got.area === area ? got.read : { status: "loading" };
}

/** A tier's competitors by id, its name each. */
const byId = (places: readonly { id: string; name: string }[]) => new Map(places.map((p) => [p.id, p.name]));

/** What leaves and joins each tier, and Excluded (`null`), going from `head` to `staged`. */
export function moves(head: Tiers, staged: Tiers): { tier: string | null; left: string[]; joined: string[] }[] {
  const of = (t: Tiers, tier: string | null) => (tier === null ? byId(t.excluded) : byId(t.tiers.find((x) => x.name === tier)?.competitors ?? []));
  const names = [...new Set([...head.tiers.map((t) => t.name), ...staged.tiers.map((t) => t.name)])];
  return [...names, null].flatMap((tier) => {
    const [was, now] = [of(head, tier), of(staged, tier)];
    const left = [...was].filter(([id]) => !now.has(id)).map(([, name]) => name);
    const joined = [...now].filter(([id]) => !was.has(id)).map(([, name]) => name);
    return left.length + joined.length === 0 ? [] : [{ tier, left, joined }];
  });
}
