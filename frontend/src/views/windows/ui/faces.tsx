"use client";

import { useResource } from "@evinvest/api/react";
import { Skeleton, useSection } from "@evinvest/uikit";
import { mayOpen } from "@evinvest/views";
import { type LucideIcon, Bell, Crosshair, Layers, Library, Mail, MapPin, Plus, QrCode, Store, Tag, Trash2 } from "lucide-react";
import { type ComponentType, useEffect, useMemo } from "react";

import { alerts as alertKeys } from "@/entities/alerts";
import { ISSUES, type KeyOf, type Kind, type WinKey, closeWindow, categoryName, gmbs as gmbsKeys, googleName, issueOf, issueText, kit as kitKeys, narrowed, openWindow, pageOf, scopeKeys, trades as tradesKeys, trash as trashKeys, under, useBrands, useCategories, useGmails, useGmbTags, useTrade, useTrades, useTrash, windowKeys } from "@/entities/gmb";
import { useMe } from "@/entities/session";
import { AddPanel } from "@/features/add-gmb";
import { CoverageWindow, coverageKeys } from "@/features/coverage";
import { demandAt, setMapPanelOpen, setMapView, usePlacement } from "@/features/placement-overlay";
import { ScansWindow, scanKeys } from "@/features/rank-scan";
import { api } from "@/shared/api";
import { VIEWS } from "@/shared/api/views";
import { type T, useLocale, useT } from "@/shared/i18n";
import { AlertSettings, Alerts, AlertsTitle } from "@/views/alerts";
import { AccountWindow } from "@/views/home/ui/account-window";
import { BrandWindow } from "@/views/home/ui/brand-window";
import { GbpBody, GbpTitle } from "@/views/home/ui/gbp-window";
import { LibraryWindow } from "@/views/home/ui/library-window";
import { CategoriesWindow, TradeWindow } from "@/views/home/ui/trade-window";
import { TrashWindow } from "@/views/home/ui/trash-window";
import { KitBody, KitTitle } from "@/views/kit";

/** A section of the page's search, shared by the kinds naming it. */
interface Shelf {
  id: string;
  prefix: string;
  title: (t: T) => string;
}

/** A window search finds: its key, what tells it from its namesakes, and the keymap leaf opening it too. */
interface Found<K extends Kind> {
  k: KeyOf<K>;
  subtitle?: string;
  keywords?: readonly string[];
  binding?: string;
}

interface Face<K extends Kind> {
  icon: LucideIcon;
  shelf: Shelf;
  /** Every window of the kind the caller holds, in the order search ranks them among equal matches. */
  useFound: () => readonly Found<K>[];
  /** Its width over the map, in px. */
  width: number | ((k: KeyOf<K>) => number);
  /** Over the map at its right, not its middle: what it reads is drawn on the map beside it. */
  beside?: (k: KeyOf<K>) => boolean;
  /** Over the map its title bar's, as a page its header's. */
  Title: ComponentType<{ k: KeyOf<K>; page: boolean }>;
  /** The same over the map and as a page. */
  Body: ComponentType<{ k: KeyOf<K>; page: boolean }>;
}

const Loading = () => <Skeleton className="m-4 h-64" />;

function AccountBody({ k }: { k: KeyOf<"account"> }) {
  const gmails = useGmails();
  const gmail = gmails.status === "ok" ? (gmails.data.gmails.find((g) => g.id === k.gmail) ?? null) : undefined;
  // removed, here or in another tab
  useEffect(() => {
    if (gmail === null) closeWindow(k);
  }, [gmail, k]);
  if (gmails.status !== "ok" || gmail === undefined) return <Loading />;
  if (gmail === null) return null;
  return <AccountWindow gmail={gmail} tab={k.tab} connection={k.connection ?? null} gbps={under(gmails.data, gmail.id).length} />;
}

function TradeBody({ k, page }: { k: KeyOf<"trade">; page: boolean }) {
  const gmails = useGmails();
  const categories = useCategories();
  const trade = useTrade(k.trade, k.country);
  if (gmails.status !== "ok" || categories.status !== "ok" || trade === null) return <Loading />;
  return <TradeWindow trade={trade} country={k.country} categories={categories.data.filter((c) => c.trade.id === k.trade)} gmbs={gmails.data.gmbs} page={page} />;
}

function BrandBody({ k }: { k: KeyOf<"brand"> }) {
  const gmails = useGmails();
  const categories = useCategories();
  const brands = useBrands();
  const brand = brands.status === "ok" ? (brands.data.find((b) => b.id === k.brand) ?? null) : undefined;
  // removed, here or in another tab
  useEffect(() => {
    if (brand === null) closeWindow(k);
  }, [brand, k]);
  if (gmails.status !== "ok" || categories.status !== "ok" || brand === undefined) return <Loading />;
  if (brand === null) return null;
  const category = categories.data.find((c) => c.trade.id === brand.trade && c.country === brand.country);
  if (category === undefined) throw new Error(`brand ${brand.id}'s category ${brand.trade}·${brand.country} is not read: a category holding a live brand is not deleted`);
  return <BrandWindow trade={category.trade} brand={brand} gmbs={gmails.data.gmbs} gmails={gmails.data.gmails} />;
}

function CategoriesBody() {
  const gmails = useGmails();
  if (gmails.status !== "ok") return <Loading />;
  return <CategoriesWindow gmbs={gmails.data.gmbs} />;
}

function TrashBody() {
  const trash = useTrash();
  if (trash.status !== "ok") return <Loading />;
  return <TrashWindow trash={trash.data} />;
}

function Named({ text }: { text: string }) {
  return <span className="truncate">{text}</span>;
}

const SHELF = {
  gbp: { id: "gbps", prefix: "gbp", title: (t) => t(windowKeys.find.gbps, "GBPs") },
  account: { id: "gmails", prefix: "gmail", title: (t) => t(windowKeys.find.gmails, "Gmails") },
  trade: { id: "categories", prefix: "cat", title: (t) => t(scopeKeys.categories, "Categories") },
  brand: { id: "brands", prefix: "brand", title: (t) => t(windowKeys.find.brands, "Brands") },
  kit: { id: "kits", prefix: "kit", title: (t) => t(kitKeys.list, "Review kits") },
  windows: { id: "windows", prefix: "win", title: (t) => t(windowKeys.find.windows, "Windows") },
} satisfies Record<string, Shelf>;

export const FACES = {
  // the operational tabs (02) lay out side by side; Profile and Log read as a column, as wide as the tab strip
  gbp: {
    icon: MapPin,
    shelf: SHELF.gbp,
    // what needs the operator first, most pressing first
    useFound: function useGbps() {
      const t = useT();
      const gmails = useGmails();
      const { tags } = useGmbTags();
      if (gmails.status !== "ok") return [];
      const rank = (gmb: Parameters<typeof issueOf>[0]) => {
        const issue = issueOf(gmb, tags);
        return issue === null ? ISSUES.length : ISSUES.indexOf(issue);
      };
      return narrowed(gmails.data, null, "")
        .sort((a, b) => rank(a.gmb) - rank(b.gmb))
        .map((l) => {
          const issue = issueOf(l.gmb, tags);
          return {
            k: { kind: "gbp", gmb: l.gmb.id, tab: "profile" },
            subtitle: [issue === null ? null : issueText(issue, l, tags, t), l.gmail?.gmail].filter((s) => s != null).join(" · "),
            keywords: [l.gmb.address, l.gmb.place_id].filter((s) => s !== null),
          };
        });
    },
    // the ranking's grid is drawn on the map beside it
    width: (k) => (k.tab === "profile" || k.tab === "log" ? 760 : k.tab === "ranking" ? 560 : 1000),
    beside: (k) => k.tab === "ranking",
    Title: GbpTitle,
    Body: GbpBody,
  },
  account: {
    icon: Mail,
    shelf: SHELF.account,
    useFound: function useAccounts() {
      const t = useT();
      const gmails = useGmails();
      if (gmails.status !== "ok") return [];
      return gmails.data.gmails.map((g) => ({ k: { kind: "account", gmail: g.id, tab: "connections" }, subtitle: t(windowKeys.find.gbpCount, "{n} GBPs", { n: under(gmails.data, g.id).length }) }));
    },
    width: 768,
    Title: function AccountTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: AccountBody,
  },
  trade: {
    icon: Tag,
    shelf: SHELF.trade,
    useFound: function useTradesFound() {
      const gmails = useGmails();
      const trades = useTrades(gmails.status === "ok" ? gmails.data.gmbs : []);
      return (trades ?? []).flatMap(({ trade, setUp }) => (setUp.length === 0 ? [null] : setUp).map((country) => ({ k: { kind: "trade", trade: trade.id, country } })));
    },
    width: 768,
    Title: function TradeTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: TradeBody,
  },
  brand: {
    icon: Store,
    shelf: SHELF.brand,
    useFound: function useBrandsFound() {
      const brands = useBrands();
      const gmails = useGmails();
      if (brands.status !== "ok" || gmails.status !== "ok") return [];
      return brands.data.map((b) => ({ k: { kind: "brand", brand: b.id }, subtitle: [gmails.data.gmails.find((g) => g.id === b.gmail_id)?.gmail, b.country].filter((s) => s !== undefined).join(" · ") }));
    },
    width: 768,
    Title: function BrandTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: BrandBody,
  },
  categories: {
    icon: Tag,
    shelf: SHELF.windows,
    useFound: () => [{ k: { kind: "categories" } }],
    width: 768,
    Title: function CategoriesTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: CategoriesBody,
  },
  library: {
    icon: Library,
    shelf: SHELF.windows,
    useFound: () => [{ k: { kind: "library", listing: null } }],
    width: 1000,
    Title: function LibraryTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: function LibraryBody({ k, page }) {
      return <LibraryWindow listing={k.listing} page={page} />;
    },
  },
  trash: {
    icon: Trash2,
    shelf: SHELF.windows,
    useFound: () => [{ k: { kind: "trash" }, binding: "trash" }],
    width: 768,
    Title: function TrashTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: TrashBody,
  },
  alerts: {
    icon: Bell,
    shelf: SHELF.windows,
    useFound: () => [{ k: { kind: "alerts", at: {} }, binding: "alerts" }],
    width: (k) => (k.at.settings === true ? 1000 : 900),
    Title: ({ k }) => <AlertsTitle at={k.at} />,
    Body: ({ k, page }) => (k.at.settings === true ? <AlertSettings page={page} /> : <Alerts at={k.at} page={page} />),
  },
  scans: {
    icon: Crosshair,
    shelf: SHELF.windows,
    useFound: () => [],
    width: 640,
    Title: function ScansTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: function ScansBody({ k }) {
      const placement = usePlacement();
      const shown = placement.status === "ok" ? placement.data : null;
      const demand = useMemo(() => (shown === null ? null : { shown, demandAt }), [shown]);
      return <ScansWindow key={k.at} at={k.at} demand={demand} study={(area) => (setMapView({ area }), setMapPanelOpen(true))} />;
    },
  },
  coverage: {
    icon: Layers,
    shelf: SHELF.windows,
    useFound: () => [{ k: { kind: "coverage", calendar: null, edit: null } }],
    width: 420,
    beside: () => true,
    Title: function CoverageTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: ({ k }) => <CoverageWindow at={{ calendar: k.calendar, edit: k.edit }} />,
  },
  add: {
    icon: Plus,
    shelf: SHELF.windows,
    useFound: () => [{ k: { kind: "add", at: {} } }],
    width: 448,
    Title: function AddTitle({ k }) {
      return <Named text={useWindowLabel()(k)} />;
    },
    Body: function AddBody({ k, page }) {
      return <AddPanel key={JSON.stringify(k.at)} at={k.at} page={page} />;
    },
  },
  kit: {
    icon: QrCode,
    shelf: SHELF.kit,
    useFound: function useKits() {
      const kits = useResource(api, "/kits");
      if (kits.status !== "ok") return [];
      return [{ k: { kind: "kit", at: { kit: "" } }, binding: "kits" }, ...kits.data.kits.map((kit) => ({ k: { kind: "kit" as const, at: { kit: kit.slug } } }))];
    },
    width: 896,
    Title: ({ k }) => <KitTitle at={k.at} />,
    Body: ({ k }) => <KitBody at={k.at} />,
  },
} satisfies { [K in Kind]: Face<K> };

export const faceOf = (k: WinKey) => FACES[k.kind] as Face<Kind>;

function Findable({ kind, label }: { kind: Kind; label: (k: WinKey) => string }) {
  const t = useT();
  const me = useMe();
  const face = FACES[kind] as Face<Kind>;
  const found = face.useFound();
  const Icon = face.icon;
  useSection(
    { id: face.shelf.id, title: face.shelf.title(t), prefix: face.shelf.prefix, verb: t(windowKeys.find.open, "Open") },
    found
      .filter((f) => mayOpen(VIEWS, pageOf(f.k).view, me.permissions))
      .map((f) => ({
        id: JSON.stringify(f.k),
        title: label(f.k),
        icon: <Icon aria-hidden />,
        ...(f.subtitle !== undefined && f.subtitle !== "" && { subtitle: f.subtitle }),
        ...(f.keywords !== undefined && { keywords: f.keywords }),
        ...(f.binding !== undefined && { binding: f.binding }),
        run: () => openWindow(f.k),
      })),
  );
  return null;
}

/** Every window the caller holds, in the page's search. */
export function FindWindows() {
  const label = useWindowLabel();
  return (Object.keys(FACES) as Kind[]).map((kind) => <Findable key={kind} kind={kind} label={label} />);
}

const LABEL = {
  categories: (t) => t(scopeKeys.categories, "Categories"),
  library: (t) => t(tradesKeys.library, "Library"),
  trash: (t) => t(trashKeys.title, "Trash"),
  alerts: (t) => t(alertKeys.title, "Alerts"),
  add: (t) => t(gmbsKeys.gmb.add, "Add a GBP"),
  scans: (t) => t(scanKeys.window, "Rank scans"),
  coverage: (t) => t(coverageKeys.window, "Coverage"),
  kits: (t) => t(kitKeys.list, "Review kits"),
} satisfies Record<string, (t: T) => string>;

/** A window's name in the hotbar and its title: what it shows, by name once read. */
export function useWindowLabel(): (k: WinKey) => string {
  const t = useT();
  const gmails = useGmails();
  const locale = useLocale();
  const trades = useTrades(gmails.status === "ok" ? gmails.data.gmbs : []);
  const brands = useBrands();
  const kits = useResource(api, "/kits");
  return (k) => {
    switch (k.kind) {
      case "gbp": {
        const gmb = gmails.status === "ok" ? narrowed(gmails.data, null, "").find((l) => l.gmb.id === k.gmb) : undefined;
        return gmb?.gmb.name ?? `GBP ${k.gmb}`;
      }
      case "account":
        return (gmails.status === "ok" ? gmails.data.gmails.find((g) => g.id === k.gmail)?.gmail : undefined) ?? `gmail ${k.gmail}`;
      case "trade": {
        const trade = trades?.find((tr) => tr.trade.id === k.trade)?.trade;
        // shortcut: a trade neither a category nor a GBP of the caller's holds any more goes by its gcid; name it off Google's list once that happens to someone
        if (trade === undefined) return k.country === null ? k.trade : `${k.trade} · ${k.country}`;
        return k.country === null ? googleName(trade, locale) : categoryName(trade, k.country, locale);
      }
      case "brand":
        return (brands.status === "ok" ? brands.data.find((b) => b.id === k.brand)?.name : undefined) ?? `brand ${k.brand}`;
      case "categories":
      case "library":
      case "trash":
      case "alerts":
      case "scans":
      case "coverage":
      case "add":
        return LABEL[k.kind](t);
      case "kit":
        return k.at.kit === "" ? LABEL.kits(t) : ((kits.status === "ok" ? kits.data.kits.find((x) => x.slug === k.at.kit)?.name : undefined) ?? k.at.kit);
    }
  };
}
