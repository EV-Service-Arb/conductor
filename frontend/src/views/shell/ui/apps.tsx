"use client";

import { Count, type NavIcon, type NavSection } from "@evinvest/uikit";
import { useResource } from "@evinvest/api/react";
import { Bot, ChartColumn, Coins, Globe, History, Inbox, KeyRound, Mail, Plus, QrCode, Settings, ShieldCheck, Star } from "lucide-react";
import type { ReactNode } from "react";
import { href, mayOpen } from "@evinvest/views";

import { kit as kitKeys, windowAt } from "@/entities/gmb";
import { mail, shownIn, useCases } from "@/entities/mail";
import { seesSites, useMe } from "@/entities/session";
import { SitesElement } from "@/features/sites-element";
import { api } from "@/shared/api";
import { VIEWS } from "@/shared/api/views";
import { useT, admin, nav, history } from "@/shared/i18n";
import { type At, useAt, useCarried } from "@/shared/lib/location";

export interface App {
  href: string;
  label: string;
  icon: NavIcon;
  description: string;
  here: boolean;
  /** What waits there. */
  badge?: ReactNode;
  /** Its own views: the outline's section while it is open, its top-bar item's menu on hover. */
  section: NavSection;
}

/** The caller's apps, in the top bar's order. */
export function useApps(onNavigate?: () => void): App[] {
  const t = useT();
  const me = useMe();
  const at = useAt();
  const carried = useCarried();
  const { shown } = useCases();
  const badge = <Count tone="primary" count={shown === null ? 0 : shownIn(shown, "needs_you").length} label={(n) => t(mail.count, "{n} need you", { n })} />;
  const link = (to: At) => href(VIEWS, to, carried);
  const kits = useResource(api, "/kits");
  const map = windowAt(null, false, at);
  const editingAt: At = { view: "home", params: { ...(map.view === "home" && map.params), kit: "", kit_edit: true } };
  const adminItems = [
    ...(mayOpen(VIEWS, "admin_tokens", me.permissions)
      ? [{ id: "tokens", href: link({ view: "admin_tokens", params: {} }), label: t(admin.tokens, "Tokens"), icon: Coins, description: t(admin.tokens.description, "Prices, spending and everyone's balance") }]
      : []),
    ...(mayOpen(VIEWS, "sources", me.permissions) ? [{ id: "sources", href: link({ view: "sources", params: {} }), label: t(nav.sources, "Sources"), icon: KeyRound, description: t(admin.sources.description, "Source keys and the sites they connect") }] : []),
  ];
  return [
    ...(seesSites(me)
      ? [
          {
            href: link({ view: "sites", params: { below: "" } }),
            label: t(nav.sites, "Sites"),
            icon: Globe,
            description: t(nav.sites.description, "Leads, locations, pricing, invoices"),
            here: at.view === "sites",
            section: {
              id: "sites",
              label: t(nav.sites, "Sites"),
              icon: Globe,
              menu: true,
              // A click on one of its links has routed (CONTRACT §9).
              content: (
                <div onClick={() => onNavigate?.()}>
                  <SitesElement tag="mfe-sites-nav" />
                </div>
              ),
            },
          },
        ]
      : []),
    {
      href: link({ view: "kits", params: {} }),
      label: t(nav.kits, "Review kits"),
      icon: QrCode,
      description: t(nav.kits.description, "Each kit's GBPs, their QRs, drafts and photos"),
      here: at.view === "kits" || at.view === "kit" || at.view === "kit_gmb" || at.view === "kit_pool",
      section: {
        id: "kits",
        items: [
          // over the map from the map, else its page: where its window opens
          ...(kits.status === "ok" ? kits.data.kits : []).map((k) => ({
            id: `kit:${k.slug}`,
            href: link(windowAt({ kind: "kit", at: { kit: k.slug } }, at.view !== "home", at)),
            label: k.name,
            icon: QrCode,
            description: t(kitKeys.list.members, "{n} GBPs", { n: k.members }),
          })),
          { id: "new", href: link(editingAt),  label: t(kitKeys.list.new, "New"), icon: Plus, description: t(nav.kits.new, "Draw an area on the map, tick its GBPs") },
        ],
      },
    },
    {
      href: link({ view: "history", params: {} }),
      label: t(nav.history, "Profile History"),
      icon: History,
      description: t(nav.history.description, "Every change to the GBPs through time: reviews, verification, emails, edits"),
      here: at.view === "history" || at.view === "history_gbp" || at.view.startsWith("review_archive"),
      section: {
        id: "history",
        items: [
          { id: "changes", href: link({ view: "history", params: {} }), label: t(history.changes, "Changes"), icon: History, description: t(history.changes.description, "Everything that happened to the GBPs, newest first") },
          { id: "reviews", href: link({ view: "review_archive.mine.home", params: {} }), label: t(history.reviews, "Reviews"), icon: Star, description: t(history.reviews.description, "Each GBP's reviews and their state") },
          { id: "settings", href: link({ view: "review_archive.mine.settings", params: {} }), label: t(history.settings, "Settings"), icon: Settings, description: t(history.settings.description, "How the reviews are scanned and kept") },
        ],
      },
    },
    {
      href: link({ view: "email", params: {} }),
      label: t(nav.email, "Email"),
      icon: Mail,
      description: t(nav.email.description, "Google's mail about the GBPs, and the replies"),
      here: at.view === "email",
      badge,
      section: {
        id: "email",
        items: [
          { id: "threads", href: link({ view: "email", params: {} }), label: t(mail.tab.threads, "Threads"), icon: Inbox, badge, description: t(mail.tab.threads.description, "Each conversation and notice, and whose turn it is"), match: () => at.view === "email" && at.params.show !== "automatic" && at.params.show !== "stats" && at.params.show !== "settings" },
          { id: "automatic", href: link({ view: "email", params: { show: "automatic" } }), label: t(mail.tab.automatic, "Automatic replies"), icon: Bot, description: t(mail.tab.automatic.description, "Which GBPs' mail is answered by itself"), match: () => at.view === "email" && at.params.show === "automatic" },
          { id: "stats", href: link({ view: "email", params: { show: "stats" } }), label: t(mail.tab.stats, "Stats"), icon: ChartColumn, description: t(mail.tab.stats.description, "What it took to get what Google was asked for"), match: () => at.view === "email" && at.params.show === "stats" },
          { id: "settings", href: link({ view: "email", params: { show: "settings" } }), label: t(mail.tab.settings, "Settings"), icon: Settings, description: t(mail.tab.settings.description, "When Google is asked again, and when you are told"), match: () => at.view === "email" && at.params.show === "settings" },
        ],
      },
    },
    ...(adminItems[0] !== undefined
      ? [
          {
            href: adminItems[0].href,
            label: t(nav.admin, "Admin"),
            icon: ShieldCheck,
            description: t(nav.admin.description, "Prices, everyone's tokens, source keys"),
            here: at.view === "admin_tokens" || at.view === "sources",
            section: { id: "admin", items: adminItems },
          },
        ]
      : []),
  ];
}
