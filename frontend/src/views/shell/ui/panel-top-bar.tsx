"use client";

import {
  Button,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
  FindField,
  type NavGroup,
  type NavIcon,
  NavMenu,
  NavMenuList,
  NavigationMenu,
  NavigationMenuList,
  Sheet,
  SheetContent,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
  TopBar,
  cn,
  navigationMenuTriggerStyle,
  useBinding,
  useKeymap,
} from "@evinvest/uikit";
import { ArrowUpRight, Globe, MapPin, Menu, PanelLeftClose, PanelLeftOpen, Wallet } from "lucide-react";
import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";

import { ReplicaChips } from "@/entities/replica";
import { ActingAsBadge, DevSignInBadge, useMe } from "@/entities/session";
import { held, usd, useTokens, tokens as tokensKeys } from "@/entities/tokens";
import { AccountChip } from "@/features/account-chip";
import { AlertBell } from "@/features/alert-bell";
import { AssistantToggle } from "@/features/assistant";
import { useSignOut } from "@/features/sign-out";

import { PANEL } from "@config";
import { mayOpen } from "@evinvest/views";

import { VIEWS } from "@/shared/api/views";

import { safeLocalPath } from "@/shared/api";
import { ViewLink, go, linkTo, useAt, usePath } from "@/shared/lib/location";
import { LOCALES, type Locale, chooseLocale, useLocale, useT, nav, keys as keysKeys, usage } from "@/shared/i18n";

import { toggleSidebar, useSidebarFolded } from "../model/sidebar";
import { type App, useApps } from "./apps";
import { ShellOnboarding } from "./onboarding";
import { Outline } from "./outline";
import { app as appKeys, apps as appsKeys } from "../model/i18n";

/**
 * `[sidebar] [Service-Arb⌄] [Sites] [Review Archive] … [tokens] [wallet] [assistant] [bell] [language] [chip] [≡ Sources, Usage]`; on a phone
 * the screens go into a Sheet, with the outline. The end slot is right-anchored, so the tokens appearing or changing width
 * grow leftwards and never move the icons.
 */
export function PanelTopBar() {
  const t = useT();
  const me = useMe();
  const signOut = useSignOut();
  const pathname = usePath();
  const at = useAt();
  const apps = useApps();
  const switcher = useSwitcherGroups();
  const [open, setOpen] = useState(false);
  const appsNav = useRef<HTMLElement>(null);
  useAppsThatFit(appsNav, apps);

  useEffect(() => {
    // a sites element's link it does not route itself; the account chip's own bubbles from the chip
    const onNavigate = (e: Event) => {
      if (e.target !== window) return;
      const href: unknown = (e as CustomEvent<{ href?: unknown }>).detail?.href;
      const path = typeof href === "string" ? safeLocalPath(href) : null;
      if (path === null) throw new Error(`ev:navigate: not a path on this origin: ${String(href)}`);
      e.preventDefault();
      setOpen(false);
      go(path);
    };
    window.addEventListener("ev:navigate", onNavigate);
    return () => window.removeEventListener("ev:navigate", onNavigate);
  }, []);

  return (
    <TopBar
      className="px-2"
      start={
        <>
          <Sheet open={open} onOpenChange={setOpen}>
            <SheetTrigger asChild>
              <Button type="button" variant="ghost" size="sm" icon className="md:hidden" aria-label={t(nav.menu, "Menu")}>
                <Menu aria-hidden />
              </Button>
            </SheetTrigger>
            <SheetContent side="left" className="w-72 gap-2 p-4">
              <SheetHeader className="flex-row items-center gap-2 p-0">
                <SheetTitle>{t(appKeys.name, "Service-Arb")}</SheetTitle>
                <DevSignInBadge />
                <ActingAsBadge />
                <LanguageMenu />
              </SheetHeader>
              <NavMenuList groups={switcher} pathname={pathname} linkComponent={ViewLink} onNavigate={() => setOpen(false)} className="w-auto" />
              <div className="border-t border-border pt-2">
                <Outline folded={false} onNavigate={() => setOpen(false)} className="h-auto w-auto border-r-0 bg-transparent p-0" />
              </div>
              <OwnScreens className="flex-col items-stretch border-t border-border pt-2" onNavigate={() => setOpen(false)} />
            </SheetContent>
          </Sheet>
          <SidebarToggle />
          <AppSwitcher />
          <DevSignInBadge className="hidden lg:inline-flex" />
          <NavigationMenu ref={appsNav} viewport={false} className="ml-4 hidden md:flex" aria-label={t(nav.primary, "Main navigation")}>
            <NavigationMenuList>
              {apps.map((a) => (
                <AppItem key={a.href} app={a} menu={!a.here} />
              ))}
            </NavigationMenuList>
          </NavigationMenu>
        </>
      }
      end={
        <div className="flex items-center gap-1">
          <FindField className="mr-2 hidden w-56 xl:flex" />
          <OwnScreens bar className="hidden lg:flex" />
          {PANEL.assistant && at.view !== "assistant" && <AssistantToggle />}
          <ReplicaChips />
          <AlertBell />
          <LanguageMenu className="hidden md:inline-flex" />
          <ActingAsBadge className="ml-1" />
          <ShellOnboarding />
          <AccountChip me={me} onSignOut={signOut} className="ml-1" />
          <ScreensMenu />
        </div>
      }
    />
  );
}

/** A worker's bar (Figma Connections, contractor shell): the mark home to their jobs, the bell, the account. */
export function WorkerTopBar() {
  const t = useT();
  const me = useMe();
  const signOut = useSignOut();
  return (
    <TopBar
      className="px-2"
      start={
        <ViewLink to={{ view: "sites.jobs", params: {} }} className="px-2 text-base font-semibold whitespace-nowrap text-ink">
          {t(appKeys.name, "Service-Arb")}
        </ViewLink>
      }
      end={
        <div className="flex items-center gap-1">
          <AlertBell />
          <AccountChip me={me} onSignOut={signOut} className="ml-1" />
        </div>
      }
    />
  );
}

/** The apps the end slot leaves no room for are hidden from the last: the switcher's menu lists them all. */
function useAppsThatFit(nav: RefObject<HTMLElement | null>, apps: readonly App[]) {
  useLayoutEffect(() => {
    const list = nav.current;
    const bar = list?.closest<HTMLElement>("[data-slot=top-bar]");
    const start = bar?.querySelector<HTMLElement>("[data-slot=top-bar-start]");
    const end = bar?.querySelector<HTMLElement>("[data-slot=top-bar-end]");
    if (!list || !bar || !start || !end) throw new Error("the apps' menu sits in the TopBar's start");
    const fit = () => {
      const items = [...list.querySelectorAll<HTMLElement>(":scope [data-slot=navigation-menu-list] > [data-slot=navigation-menu-item]")];
      for (const item of items) item.style.display = "";
      for (const item of items.toReversed()) {
        if (start.scrollWidth <= start.clientWidth) break;
        item.style.display = "none";
      }
    };
    const watch = new ResizeObserver(fit);
    watch.observe(bar);
    watch.observe(end);
    return () => watch.disconnect();
  }, [nav, apps]);
}

/** The open app has none: the outline shows its views, whole or in its icons' flyouts, so the menu would only repeat them. */
function AppItem({ app, menu }: { app: App; menu: boolean }) {
  const pathname = usePath();
  return (
    <NavMenu label={app.badge === undefined ? app.label : <span className="flex items-center gap-1.5">{app.label}{app.badge}</span>} href={app.href} current={app.here} linkComponent={ViewLink}>
      {menu ? "content" in app.section ? app.section.content : <NavMenuList groups={[app.section]} pathname={pathname} linkComponent={ViewLink} /> : undefined}
    </NavMenu>
  );
}

/** The outline beside the page, whole or folded to its icons; a phone has it in the Sheet instead. */
function SidebarToggle() {
  const t = useT();
  const folded = useSidebarFolded();
  const keys = useKeymap().bound.get("sidebar")?.sequence;
  useBinding({ on: { key: "s" }, id: "sidebar", run: { label: t(keysKeys.sidebar, "Sidebar: fold or unfold"), run: toggleSidebar } });
  const Icon = folded ? PanelLeftOpen : PanelLeftClose;
  return (
    <Button
      type="button"
      variant="ghost"
      size="sm"
      icon
      className="hidden md:inline-flex"
      onClick={toggleSidebar}
      aria-pressed={folded}
      aria-label={t(keysKeys.sidebar, "Sidebar: fold or unfold")}
      title={keys === undefined ? t(keysKeys.sidebar, "Sidebar: fold or unfold") : `${t(keysKeys.sidebar, "Sidebar: fold or unfold")} · ${keys}`}
    >
      <Icon aria-hidden />
    </Button>
  );
}

/** Each link with its mark, painted in the row's ink like the lucide icons beside it. */
const LINKS = PANEL.links.map((l) => ({
  ...l,
  icon: function LinkIcon({ className }: { className?: string }) {
    return <span aria-hidden className={cn("bg-current mask-contain mask-center mask-no-repeat", className)} style={{ maskImage: `url(${l.icon})` }} />;
  } satisfies NavIcon,
}));

/** Service-Arb's home and apps, then the configured links: the switcher's menu, and the phone's Sheet. */
function useSwitcherGroups(): NavGroup[] {
  const t = useT();
  const apps = useApps();
  return [
    {
      id: "apps",
      label: t(appKeys.name, "Service-Arb"),
      items: [
        { id: "home", href: linkTo({ view: "home", params: {} }), label: t(nav.home, "Home"), icon: MapPin, description: t(nav.home.description, "Every GBP on one map"), match: "exact" },
        ...apps.map((a) => ({ id: a.href, href: a.href, label: a.label, icon: a.icon, description: a.description, badge: a.badge })),
      ],
    },
    {
      id: "elsewhere",
      label: t(appsKeys.elsewhere, "Elsewhere"),
      items: LINKS.map((l) => ({
        id: l.name,
        href: l.href,
        label: l.name,
        icon: l.icon,
        description: l.description(t),
        external: true,
        ...(l.newTab && { target: "_blank" as const, trailing: <ArrowUpRight aria-hidden className="size-4 shrink-0 text-ink-soft" /> }),
      })),
    },
  ];
}

function AppSwitcher() {
  const t = useT();
  const pathname = usePath();
  const home = useAt().view === "home";
  const groups = useSwitcherGroups();
  return (
    <NavigationMenu viewport={false} className="hidden md:flex" aria-label={t(appsKeys.switch, "Switch service")}>
      <NavigationMenuList>
        <NavMenu label={<span className="text-base font-semibold whitespace-nowrap text-ink">{t(appKeys.name, "Service-Arb")}</span>} href={linkTo({ view: "home", params: {} })} current={home} linkComponent={ViewLink} className="shrink-0 px-2">
          <NavMenuList groups={groups} pathname={pathname} linkComponent={ViewLink} />
        </NavMenu>
      </NavigationMenuList>
    </NavigationMenu>
  );
}

function LanguageMenu({ className }: { className?: string }) {
  const t = useT();
  const locale = useLocale();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="ghost" size="sm" icon className={className} aria-label={t(nav.language, "Language")}>
          <Globe aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuRadioGroup value={locale} onValueChange={(l) => chooseLocale(l as Locale)}>
          {Object.entries(LOCALES).map(([l, name]) => (
            <DropdownMenuRadioItem key={l} value={l} lang={l}>
              {name}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The caller's own screens, beside the account chip, left to right; the wallet as it is built. */
const OWN: readonly ("usage" | "tokens" | "wallet")[] = ["usage", "tokens", ...(PANEL.walletPage ? (["wallet"] as const) : [])];

/** The screens the bar keeps behind its menu at any width (the rest join them below lg); a phone's Sheet lists them all. */
const inMenu = (id: string): id is "usage" => id === "usage";

function ScreensMenu() {
  const t = useT();
  const at = useAt();
  const me = useMe();
  const label = { usage: t(usage.title, "Usage"), tokens: t(nav.tokens, "Tokens"), wallet: t(nav.wallet, "Wallet") };
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="ghost" size="sm" icon className="hidden md:inline-flex" aria-label={t(nav.menu, "Menu")}>
          <Menu aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-48">
        {OWN
          .filter((id) => mayOpen(VIEWS, id, me.permissions))
          .map((id) => (
            <DropdownMenuItem key={id} asChild className={inMenu(id) ? undefined : "lg:hidden"}>
              <ViewLink to={{ view: id, params: {} }} aria-current={at.view === id ? "page" : undefined}>
                {label[id]}
              </ViewLink>
            </DropdownMenuItem>
          ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The caller's own screens; Tokens is labelled with what they hold, credits and wallet, in dollars and tokens beneath. */
function OwnScreens({ bar = false, className, onNavigate }: { bar?: boolean; className?: string; onNavigate?: () => void }) {
  const t = useT();
  const me = useMe();
  const tokens = useTokens();
  const at = useAt();
  const label = {
    usage: t(usage.title, "Usage"),
    tokens:
      tokens.status === "ok" ? (
        <span className="flex flex-col items-start leading-tight">
          {usd(held(tokens.data))}
          <span className="text-[0.625rem] text-ink-soft">{t(tokensKeys.worth, "≈ {n} tokens", { n: Math.round(held(tokens.data) / tokens.data.token_usd_micros) })}</span>
        </span>
      ) : (
        t(nav.tokens, "Tokens")
      ),
    wallet: t(nav.wallet, "Wallet"),
  };
  return (
    <div className={cn("flex items-center gap-1", className)}>
      {OWN
        .filter((id) => !(bar && inMenu(id)) && mayOpen(VIEWS, id, me.permissions))
        .map((id) => {
        const here = at.view === id;
        return (
          <ViewLink key={id} to={{ view: id, params: {} }} onClick={() => onNavigate?.()} aria-current={here ? "page" : undefined} className={cn(navigationMenuTriggerStyle(), "justify-start gap-2", id === "wallet" && "md:size-8 md:justify-center md:px-0", here && "bg-hover/50")}>
            {id === "wallet" && <Wallet aria-hidden className="size-4" />}
            {/* the wallet is an icon in the bar, a labelled row in the sheet */}
            <span className={cn(id === "tokens" && "tabular-nums", id === "wallet" && "md:sr-only")}>{label[id]}</span>
          </ViewLink>
        );
      })}
    </div>
  );
}
