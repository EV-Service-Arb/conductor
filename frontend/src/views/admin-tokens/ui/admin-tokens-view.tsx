"use client";

import { useResource } from "@evinvest/api/react";
import { Button, PageFrame, Settled, Skeleton } from "@evinvest/uikit";
import { type Band, Dock, type DockHandle, type Layouts, type Panel } from "@evinvest/tilers-react";
import { type CSSProperties, type Ref, useRef, useState } from "react";

import { useMe } from "@/entities/session";
import { tokens } from "@/entities/tokens";
import { api, ok } from "@/shared/api";
import type { DockLayouts, TokenHolder } from "@/shared/api/schema";
import { HoldersCard } from "./holders-card";
import { MetersCard } from "./meters-card";
import { GrantDialog } from "@/features/grant-tokens";
import { PricesCard } from "@/features/price-tokens";
import { useT } from "@/shared/i18n";
import { EmptyState } from "@/shared/ui/empty-state";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { mayOpen } from "@evinvest/views";
import type { PATHS } from "@/shared/api/paths";
import { VIEWS } from "@/shared/api/views";

const GRAFANA: (typeof PATHS)[number] = "/grafana";

/** The kit's tokens as tilers' theme; a tile is the card, so the cards inside drop their own chrome. */
const THEME = {
  "--tl-group-bg": "var(--card)",
  "--tl-tabstrip-bg": "var(--secondary)",
  "--tl-tab-bg": "var(--secondary)",
  "--tl-tab-border": "var(--border)",
  "--tl-tab-active-bg": "var(--card)",
  "--tl-tab-active-fg": "var(--ink)",
  "--tl-fg": "var(--ink-soft)",
  "--tl-accent": "var(--primary)",
  "--tl-content-pad": "0",
} as CSSProperties;

const saved = (l: DockLayouts): Layouts => Object.fromEntries(Object.entries(l).filter(([, v]) => v !== null));

/** Prices, everyone's spending and balances, for whoever grants tokens: one dock, tabbed until the person arranges it. */
export function AdminTokensView() {
  const t = useT();
  const me = useMe();
  const layouts = useResource(api, "/me/layouts/{dock}", { params: { path: { dock: "admin_tokens" } } });
  const dock = useRef<DockHandle>(null);
  const [resets, setResets] = useState(0);

  if (!mayOpen(VIEWS, "admin_tokens", me.permissions)) {
    return (
      <PageFrame breakpoint="md" title={t(tokens.admin.title, "Tokens of everyone")}>
        <ErrorState failure={{ code: "forbidden", error: "" }} />
      </PageFrame>
    );
  }

  const save = (band: Band, layout: string) =>
    ok(api.PUT("/me/layouts/{dock}/{band}", { params: { path: { dock: "admin_tokens", band } }, body: { layout } })).then(
      () => dock.current!.notify(t(tokens.admin.layoutSaved, "Layout saved")),
      (e) => notifyFailure(e, t),
    );
  const reset = () =>
    ok(api.DELETE("/me/layouts/{dock}", { params: { path: { dock: "admin_tokens" } } })).then(
      () => setResets((n) => n + 1), // the dock reads its saved layouts once, at mount: a fresh one over none
      (e) => notifyFailure(e, t),
    );

  return (
    <PageFrame
      breakpoint="md"
      title={t(tokens.admin.title, "Tokens of everyone")}
      className="min-h-0 flex-1"
      actions={
        <div className="flex gap-2">
          <Button variant="ghost" onClick={() => dock.current!.save()} disabled={layouts.status !== "ok"}>
            {t(tokens.admin.saveLayout, "Save layout")}
          </Button>
          <Button variant="ghost" onClick={reset} disabled={layouts.status !== "ok"}>
            {t(tokens.admin.resetLayout, "Reset layout")}
          </Button>
        </div>
      }
    >
      <div style={THEME} className="relative min-h-0 flex-1 [&_[data-slot=card]]:rounded-none [&_[data-slot=card]]:border-0 [&_[data-slot=card]]:bg-transparent [&_[data-slot=card]]:shadow-none">
        {layouts.status === "error" && <ErrorState failure={layouts.failure} onRetry={layouts.reload} />}
        {layouts.status === "loading" && <Skeleton className="h-full w-full" />}
        {layouts.status === "ok" && <TokensDock key={resets} handle={dock} saved={resets === 0 ? saved(layouts.data) : {}} save={save} />}
      </div>
    </PageFrame>
  );
}

function TokensDock({ handle, saved, save }: { handle: Ref<DockHandle>; saved: Layouts; save: (band: Band, layout: string) => void }) {
  const t = useT();
  const panels: Panel[] = [
    { id: "holders", title: t(tokens.admin.holders, "Balances"), content: <Holders />, hidden: "keep" }, // its search and sort
    { id: "spending", title: t(tokens.admin.spending, "Spending"), content: <Spending />, hidden: "unmount" },
    { id: "prices", title: t(tokens.admin.prices, "Prices"), content: <Prices />, hidden: "keep" }, // unsaved price edits
    { id: "meters", title: t(tokens.admin.meters, "Meters"), content: <Meters />, hidden: "unmount" },
  ];
  return <Dock ref={handle} panels={panels} store={{ saved, save }} keys="page" />;
}

function Holders() {
  const t = useT();
  const holders = useResource(api, "/admin/tokens");
  const [changing, setChanging] = useState<TokenHolder | null>(null);
  return (
    <Settled loading={holders.status === "loading"} skeleton={<Skeleton className="h-40 w-full" />}>
      {holders.status === "error" && <ErrorState failure={holders.failure} onRetry={holders.reload} />}
      {holders.status === "ok" && holders.data.users.length === 0 && <EmptyState title={t(tokens.admin.empty, "Nobody has signed in yet.")} description="" />}
      {holders.status === "ok" && holders.data.users.length > 0 && <HoldersCard holders={holders.data.users} onChange={setChanging} />}
      {changing && (
        <GrantDialog
          holder={changing}
          onClose={() => setChanging(null)}
          onDone={() => {
            setChanging(null);
            holders.reload();
          }}
        />
      )}
    </Settled>
  );
}

function Spending() {
  const t = useT();
  return <iframe title={t(tokens.admin.spending, "Spending")} src={`${GRAFANA}/d/sa-tokens/?kiosk&hideLogo&_dash.hideLinks&theme=dark`} className="block h-full w-full" />;
}

function Prices() {
  const prices = useResource(api, "/admin/tokens/prices");
  return (
    <>
      {prices.status === "error" && <ErrorState failure={prices.failure} onRetry={prices.reload} />}
      {prices.status === "ok" && <PricesCard prices={prices.data.prices} tokenUsd={prices.data.token_usd} onSaved={prices.reload} />}
    </>
  );
}

function Meters() {
  const meters = useResource(api, "/admin/meters");
  return (
    <>
      {meters.status === "error" && <ErrorState failure={meters.failure} onRetry={meters.reload} />}
      {meters.status === "ok" && <MetersCard meters={meters.data} onSaved={meters.reload} />}
    </>
  );
}
