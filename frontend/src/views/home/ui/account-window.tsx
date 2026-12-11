"use client";

import { Settled, Skeleton, Tabs, TabsContent, TabsList, TabsTrigger, cn } from "@evinvest/uikit";
import { Mail } from "lucide-react";
import { type ReactNode, useEffect, useRef } from "react";

import { type Connection, openWindow } from "@/entities/gmb";
import { BrowserSession } from "@/features/browser-session";
import { BusinessCard } from "@/features/connect-business";
import { ImapCard } from "@/features/connect-imap";
import { BrowserCard } from "@/features/set-browser";
import { MapsKeyCard } from "@/features/set-maps-key";
import { api } from "@/shared/api";
import type { Gmail, Tab } from "@/shared/api/schema";
import { useT, account } from "@/shared/i18n";
import { useResource } from "@evinvest/api/react";
import { ErrorState } from "@/shared/ui/error-state";
import { TAB_NAME } from "./tabs";

/** A managing gmail's own window, shaped as a trade's: what it is connected to, and its browser. */
export function AccountWindow({ gmail, tab, connection, gbps }: { gmail: Gmail; tab: Tab; connection: Connection | null; gbps: number }) {
  const t = useT();
  if (!gmail.tabs.includes(tab)) throw new Error(`?tab=${tab}: not a tab of gmail ${gmail.id}'s window`);

  return (
    <section aria-label={gmail.gmail} className="flex flex-col">
      <header className="flex items-start gap-3 px-6 pt-4">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <h2 className="flex min-w-0 items-center gap-2 text-lg font-semibold text-ink">
            <Mail aria-hidden className="size-4 shrink-0 text-ink-soft" />
            <span className="truncate">{gmail.gmail}</span>
          </h2>
          <p className="text-sm text-ink-soft tabular-nums">{t(account.gbps, "{n} GBP", { n: gbps })}</p>
        </div>
      </header>
      <Tabs value={tab} onValueChange={(k) => openWindow({ kind: "account", gmail: gmail.id, tab: k as Tab })} className="px-6 pt-3">
        <TabsList aria-label={gmail.gmail}>
          {gmail.tabs.map((k) => (
            <TabsTrigger key={k} value={k}>
              {TAB_NAME[k](t)}
            </TabsTrigger>
          ))}
        </TabsList>
        <TabsContent value="connections" className="py-3">
          <Connections gmail={gmail} picked={connection} />
        </TabsContent>
        <TabsContent value="browser" className="py-3">
          <BrowserSession gmail={gmail} gmb={null} />
        </TabsContent>
      </Tabs>
    </section>
  );
}

function Connections({ gmail, picked }: { gmail: Gmail; picked: Connection | null }) {
  const connections = useResource(api, "/gmails/{id}/connections", { params: { path: { id: gmail.id } }, keep: true });
  return (
    <Settled loading={connections.status === "loading"} skeleton={<Skeleton className="h-64 w-full" />}>
      {connections.status === "error" && <ErrorState failure={connections.failure} onRetry={connections.reload} />}
      {connections.status === "ok" && (
        <div className="grid gap-4 lg:grid-cols-2">
          <Pick gmail={gmail.id} me="imap" picked={picked}>
            <ImapCard gmail={gmail} imap={connections.data.imap} onChanged={connections.reload} />
          </Pick>
          <Pick gmail={gmail.id} me="maps_key" picked={picked}>
            <MapsKeyCard gmail={gmail.id} mapsKey={connections.data.maps_key} prices={connections.data.prices} onChanged={connections.reload} />
          </Pick>
          <Pick gmail={gmail.id} me="business" picked={picked}>
            <BusinessCard gmail={gmail} business={connections.data.business} redirectUri={connections.data.business_redirect_uri} onChanged={connections.reload} />
          </Pick>
          <Pick gmail={gmail.id} me="browser" picked={picked}>
            <BrowserCard gmail={gmail.id} browser={connections.data.browser} onChanged={connections.reload} />
          </Pick>
        </div>
      )}
    </Settled>
  );
}

/** A connection's card, picked by a click or by the window's link, which then lands on it. */
function Pick({ gmail, me, picked, children }: { gmail: number; me: Connection; picked: Connection | null; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const on = picked === me;
  useEffect(() => {
    if (on) ref.current?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [on]);
  return (
    <div
      ref={ref}
      aria-current={on || undefined}
      onClickCapture={() => {
        if (!on) openWindow({ kind: "account", gmail, tab: "connections", connection: me });
      }}
      className={cn("rounded-xl", on && "ring-2 ring-ink")}
    >
      {children}
    </div>
  );
}
