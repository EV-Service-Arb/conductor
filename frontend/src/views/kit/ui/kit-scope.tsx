"use client";

import { useResource } from "@evinvest/api/react";
import { Button } from "@evinvest/uikit";
import { ChevronLeft } from "lucide-react";
import { useEffect } from "react";

import { type KitAt, kit as kitKeys, openWindow, poolOf, setOnMap } from "@/entities/gmb";
import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";
import { useButtonSize } from "@/shared/ui/touch";

import { KitOverview } from "./kit-overview";
import { KitGmb } from "./kit-gmb";
import { KitPool } from "./kit-pool";
import { KitsList } from "./kits-list";
import { useKit } from "./use-kit";

const go = (at: KitAt) => openWindow({ kind: "kit", at });

function PoolOf({ slug, pool }: { slug: string; pool: string }) {
  const kit = useKit(slug);
  const { trade, country } = poolOf(pool);
  return <KitPool trade={trade} country={country} members={kit.status === "ok" ? kit.data.gmbs : []} />;
}

/** What a kit shows at `at`, the same over the map and as a page. */
export function KitBody({ at }: { at: KitAt }) {
  const desk = useMediaQuery(DESKTOP_QUERY);
  if (at.kit === "") return <KitsList go={go} />;
  return (
    <>
      <Members slug={at.kit} />
      {at.gmb !== undefined ? <KitGmb slug={at.kit} gmb={at.gmb} go={go} /> : at.pool !== undefined ? <PoolOf slug={at.kit} pool={at.pool} /> : <KitOverview slug={at.kit} go={go} phone={!desk} />}
    </>
  );
}

/** The shown kit's GBPs, for a click on one to open it in the kit. */
function Members({ slug }: { slug: string }) {
  const kit = useResource(api, "/kits/{slug}", { params: { path: { slug }, query: { since: 0 } } }); // its members only: any period
  const members = kit.status === "ok" ? kit.data.gmbs.map((g) => g.id).join(",") : null;
  useEffect(() => {
    if (members === null) return;
    setOnMap({ kit: { slug, members: new Set(members.split(",").filter(Boolean).map(Number)) } });
    return () => setOnMap({ kit: null });
  }, [slug, members]);
  return null;
}


export function KitTitle({ at }: { at: KitAt }) {
  const t = useT();
  const button = useButtonSize();
  const name = useKitName(at.kit);
  return (
    <span className="flex min-w-0 items-center gap-1">
      {(at.gmb !== undefined || at.pool !== undefined) && (
        <Button variant="ghost" size={button("sm")} icon aria-label={t(kitKeys.up, "Up")} onClick={() => go({ kit: at.kit })}>
          <ChevronLeft aria-hidden />
        </Button>
      )}
      <span className="truncate">{at.kit === "" ? t(kitKeys.list, "Review kits") : t(kitKeys.window, "Review kit · {name}", { name })}</span>
    </span>
  );
}

/** A kit's name, its slug until the kits are read. */
export function useKitName(slug: string): string {
  const kits = useResource(api, "/kits");
  return (kits.status === "ok" ? kits.data.kits.find((k) => k.slug === slug)?.name : undefined) ?? slug;
}
