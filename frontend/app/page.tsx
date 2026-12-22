"use client";

import { Empty, EmptyHeader, EmptyTitle, Skeleton } from "@evinvest/uikit";
import type { ReactNode } from "react";

import { AccessView } from "@/views/access";
import { AccountView } from "@/views/account";
import { AdminTokensView } from "@/views/admin-tokens";
import { ApiDocsView } from "@/views/api-docs";
import { AssistantView } from "@/views/assistant";
import { ConnectView } from "@/views/connect";
import { EmailView } from "@/views/email";
import { HistoryView } from "@/views/history";
import { Home } from "@/views/home";
import { KitQr } from "@/views/kit";
import { MembersView } from "@/views/members";
import { ReviewArchiveView } from "@/views/review-archive";
import { PrivacyView } from "@/views/privacy";
import { PanelShell } from "@/views/shell";
import { SitesView } from "@/views/sites";
import { SourcesView } from "@/views/sources";
import { TokensView } from "@/views/tokens";
import { UsageView } from "@/views/usage";
import { WalletView } from "@/views/wallet";
import { WindowPage } from "@/views/windows";
import { state, useT } from "@/shared/i18n";
import { type At, useHere } from "@/shared/lib/location";

/** Every view is this one page (the server answers each with it); which one is the location's, by `VIEWS`. */
export default function Page() {
  const here = useHere();
  if (here === null) return <Skeleton className="min-h-svh rounded-none" />;
  if ("error" in here) return <NoView />;
  const { at } = here;
  // Outside the shell: whoever lands here may hold nothing it shows; privacy and connect are public.
  if (at.view === "access") return <AccessView need={at.params.need} continueTo={at.params.continue} />;
  if (at.view === "privacy") return <PrivacyView />;
  if (at.view === "connect") return <ConnectView />;
  if (at.view === "kit_qr")
    return (
      <PanelShell bare>
        <KitQr slug={at.params.slug} gmb={at.params.gmb} />
      </PanelShell>
    );
  return <PanelShell>{framed(at)}</PanelShell>;
}

function framed(at: Exclude<At, { view: "access" | "kit_qr" | "privacy" | "connect" }>): ReactNode {
  switch (at.view) {
    case "home":
      return <Home />;
    case "assistant":
      return <AssistantView />;
    case "account":
      return <AccountView />;
    case "api_docs":
      return <ApiDocsView />;
    case "sources":
      return <SourcesView />;
    case "tokens":
      return <TokensView />;
    case "admin_tokens":
      return <AdminTokensView />;
    case "usage":
      return <UsageView />;
    case "wallet":
      return <WalletView />;
    case "members":
      return <MembersView />;
    case "email":
      return <EmailView />;
    case "history":
      return <HistoryView gmb={null} />;
    case "history_gbp":
      return <HistoryView key={at.params.gmb} gmb={at.params.gmb} />;
    case "gbp":
    case "gmail":
    case "category":
    case "brand":
    case "categories":
    case "library":
    case "trash":
    case "alerts":
    case "alert_settings":
    case "adding":
    case "scans":
    case "coverage":
    case "kits":
    case "kit":
    case "kit_gmb":
    case "kit_pool":
      return <WindowPage at={at} />;
    default:
      if (at.view === "sites" || at.view.startsWith("sites.")) return <SitesView />;
      at.view satisfies `review_archive${string}` | `sites${string}`;
      return <ReviewArchiveView />;
  }
}

function NoView() {
  const t = useT();
  return (
    <Empty className="min-h-svh">
      <EmptyHeader>
        <EmptyTitle>{t(state.noView, "Nothing is at this address")}</EmptyTitle>
      </EmptyHeader>
    </Empty>
  );
}
