"use client";

import { useScans } from "@/features/rank-scan";
import { useResource } from "@evinvest/api/react";
import { Badge, Button, NativeSelect, NativeSelectOption, Skeleton, Tabs, TabsList, TabsTrigger, cn, toast } from "@evinvest/uikit";
import { CalendarClock, ChevronLeft, ChevronRight, Copy, ExternalLink, Globe, Hash, History, ImageIcon, Mail, MapPin, MonitorSmartphone, Phone, QrCode, RefreshCw, Star, Store, Tag, UserCog } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";

import { CategoryChip, GmbNote, NewBrand, type KeyOf, type Listed, LiveReviews, ROLE_NAME, STATE_NAME, STATE_TONE, closeWindow, gmbPhotoSrc, googleName, TradeName, useGoogleList, narrowed, openWindow, readyCount, under, syncGmb, useBrands, useGmails, useGmbTags, useOnMap, gmbs as gmbsKeys, windowKeys } from "@/entities/gmb";
import { GbpLog } from "@/features/gbp-log";
import { useSpendConfirm, useTokens } from "@/entities/tokens";
import { api, ok } from "@/shared/api";
import { type Closed, type Country, type GbpRole, type Gmail, type Gmb, type GmbEdit, type Tab, gbpRoleValues, mustHaveValues } from "@/shared/api/schema";
import { type T, useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { ViewLink } from "@/shared/lib/location";
import { ago } from "@/shared/lib/time";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

import { useLastWord } from "../model/last-word";
import { AppealTab } from "./appeal-tab";
import { BrowserTab } from "./browser-tab";
import { ConnectionsTab } from "./connections-tab";
import { GoogleMail } from "./google-mail";
import { Launch, TextEditor } from "./launch";
import { RankingTab } from "./ranking-tab";
import { ReviewsTab } from "./reviews-tab";
import { useSplit } from "./split";
import { StatsTab } from "./stats-tab";
import { TAB_ICON, TAB_NAME } from "./tabs";
import { VerificationTab } from "./verification-tab";

type Key = KeyOf<"gbp">;

/** The GBP the window is of, among the caller's; `undefined` while they are read. */
function useListed(gmb: number): Listed | null | undefined {
  const gmails = useGmails();
  if (gmails.status !== "ok") return undefined;
  const listed = narrowed(gmails.data, null, "").find((l) => l.gmb.id === gmb);
  // one added a moment ago postdates a list being read again
  return listed ?? (gmails.fresh ? null : undefined);
}

const CLOSED_WHY = {
  until_verified: (t) => t(windowKeys.closed.untilVerified, "Opens once Google verifies it"),
  frozen_while_verifying: (t) => t(windowKeys.closed.frozen, "Frozen while Google verifies it"),
  off_maps: (t) => t(windowKeys.closed.offMaps, "Off Maps while suspended"),
} satisfies Record<Closed, (t: T) => string>;

/** Its tabs, as its state orders them, the closed greyed with why: the title bar over the map, the strip above a narrow page. */
export function GbpTabs({ k, gmb, except }: { k: Key; gmb: Gmb; except?: Tab }) {
  const t = useT();
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current!.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [k.tab]);
  return (
    <Tabs value={k.tab} onValueChange={(tab) => openWindow({ ...k, tab: tab as Tab })} className="min-w-0 justify-center">
      <TabsList ref={list} aria-label={t(windowKeys.tabs, "Sections")} className="max-w-full justify-start overflow-x-auto">
        {gmb.tabs
          .filter(({ tab }) => tab !== except)
          .map(({ tab, closed }) => (
            <TabsTrigger key={tab} value={tab} className="flex-none" {...(closed !== null && { disabledReason: CLOSED_WHY[closed](t) })}>
              {TAB_ICON[tab]}
              {TAB_NAME[tab](t)}
              <TabBadge tab={tab} gmb={gmb} />
            </TabsTrigger>
          ))}
      </TabsList>
    </Tabs>
  );
}

/** Reviews: how many are suspended; Connections: a draft's must-haves ready. */
function TabBadge({ tab, gmb }: { tab: Tab; gmb: Gmb }) {
  const t = useT();
  const { tags } = useGmbTags();
  const suspended = tags.archive?.get(gmb.id)?.suspended ?? 0;
  if (tab === "reviews" && suspended > 0)
    return (
      <Badge tone="error" title={t(gmbsKeys.tag.suspended, "{n} reviews suspended", { n: suspended })}>
        {suspended}
      </Badge>
    );
  if (tab === "connections" && gmb.readiness !== null) return <Badge tone="neutral">{`${readyCount(gmb.readiness)}/${mustHaveValues.length}`}</Badge>;
  if (tab === "ranking") return <RankBadge gmb={gmb.id} />;
  return null;
}

/** Its latest scan's ATRP; read to its depth and found nowhere, that depth and past. */
function RankBadge({ gmb }: { gmb: number }) {
  const scans = useScans(gmb);
  const last = scans.status === "ok" ? scans.data.scans.find((s) => s.figures !== null && s.figures.answered > 0) : undefined;
  if (last === undefined) return null;
  const f = last.figures!;
  return (
    <Badge tone="neutral" title={`ATRP · ${last.setup.terms.join(", ")}`}>
      {f.found === 0 ? `${last.setup.depth}+` : f.atrp!.toFixed(1)}
    </Badge>
  );
}

export function GbpTitle({ k, page }: { k: Key; page: boolean }) {
  const t = useT();
  const listed = useListed(k.gmb);
  if (listed === undefined || listed === null) return <span />;
  if (!page) return <GbpTabs k={k} gmb={listed.gmb} />;
  return (
    <span className="flex min-w-0 items-center gap-2">
      <h2 className="truncate font-semibold text-ink">{listed.gmb.name}</h2>
      <Badge tone={STATE_TONE[listed.gmb.state]}>{STATE_NAME[listed.gmb.state](t)}</Badge>
    </span>
  );
}

/** A GBP's window: Google's profile as Sync pulled it and what the conductor holds of it, its log, and its state's own tabs; a page wide enough splits Profile beside the tab open (15c). */
export function GbpBody({ k, page }: { k: Key; page: boolean }) {
  const listed = useListed(k.gmb);
  const [setBox, wide] = useSplit(page);
  const tabs = listed?.gmb.tabs;
  // removed, here or in another tab
  useEffect(() => {
    if (listed === null) closeWindow(k);
  }, [listed, k]);
  // its state moved since the window opened, or the tab is closed in it: its first open one
  const first = tabs?.find((x) => x.closed === null)?.tab;
  const lost = tabs !== undefined && !tabs.some((x) => x.tab === k.tab && x.closed === null);
  useEffect(() => {
    if (lost && first !== undefined) openWindow({ ...k, tab: first });
  }, [lost, first, k]);
  if (listed === undefined) return <Skeleton className="m-4 h-96" />;
  if (listed === null || lost) return null;
  return (
    <div ref={setBox} className="flex min-h-0 flex-1 flex-col">
      <LocationHeader k={k} listed={listed} page={page} />
      {wide ? <Split k={k} listed={listed} page={page} /> : <Tabbed k={k} listed={listed} page={page} />}
    </div>
  );
}

/** The tab its window opens on, or its profile. */
const leads = (tab: Tab, { gmb }: Listed) => tab === "profile" || tab === gmb.tabs[0]?.tab;

function Split({ k, listed, page }: { k: Key; listed: Listed; page: boolean }) {
  const other = k.tab === "profile" ? "log" : k.tab;
  return (
    <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,36rem)_minmax(0,1fr)] divide-x divide-border">
      <section className="flex min-h-0 flex-col overflow-y-auto">
        <h3 className="flex items-center gap-2 border-b border-border px-4 py-2 text-sm font-semibold text-ink">
          {TAB_ICON.profile}
          <TabLabel tab="profile" />
        </h3>
        <Profile listed={listed} />
      </section>
      <section className="flex min-h-0 flex-col overflow-y-auto">
        <div className="flex h-10 border-b border-border">
          <GbpTabs k={{ ...k, tab: other }} gmb={listed.gmb} except="profile" />
        </div>
        <TabBody tab={other} first={leads(k.tab, listed)} listed={listed} page={page} />
      </section>
    </div>
  );
}

function Tabbed({ k, listed, page }: { k: Key; listed: Listed; page: boolean }) {
  return (
    <div className="flex min-h-0 flex-col">
      {page && (
        <div className="flex h-10 shrink-0 overflow-x-auto border-b border-border">
          <GbpTabs k={k} gmb={listed.gmb} />
        </div>
      )}
      <TabBody tab={k.tab} first={leads(k.tab, listed)} listed={listed} page={page} />
    </div>
  );
}

function TabLabel({ tab }: { tab: Tab }) {
  const t = useT();
  return <>{TAB_NAME[tab](t)}</>;
}

function TabBody({ first, ...props }: { tab: Tab; first: boolean; listed: Listed; page: boolean }) {
  return (
    <>
      <GoogleMail listed={props.listed} unfolded={first} />
      <Opened {...props} />
    </>
  );
}

function Opened({ tab, listed, page }: { tab: Tab; listed: Listed; page: boolean }) {
  switch (tab) {
    case "profile":
      return <Profile listed={listed} />;
    case "log":
      return <GbpLog gmb={listed.gmb.id} />;
    case "launch":
      return (
        <div className="p-6">
          <Launch listed={listed} page={page} />
        </div>
      );
    case "browser":
      return (
        <div className="p-6">
          <BrowserTab listed={listed} />
        </div>
      );
    case "connections":
      return <ConnectionsTab listed={listed} />;
    case "stats":
      return <StatsTab listed={listed} />;
    case "ranking":
      return <RankingTab listed={listed} />;
    case "reviews":
      return <ReviewsTab listed={listed} />;
    case "verification":
      return <VerificationTab listed={listed} />;
    case "appeal":
      return <AppealTab listed={listed} />;
  }
}

/** What every tab sits under (02): who it is, how it stands, where it is; the GBPs in the map's view a step away. */
function LocationHeader({ k, listed: { gmb, gmail }, page }: { k: Key; listed: Listed; page: boolean }) {
  const t = useT();
  const { tags } = useGmbTags();
  const archive = tags.archive?.get(gmb.id);
  const site = tags.sites?.get(gmb.id);
  const dot = <span aria-hidden>·</span>;
  return (
    <header className="flex shrink-0 flex-col gap-1 border-b border-border px-5 py-3">
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        {/* as a page, its title's */}
        {!page && (
          <>
            <h2 className="min-w-0 truncate text-lg font-semibold text-ink">{gmb.name}</h2>
            <Badge tone={STATE_TONE[gmb.state]}>{STATE_NAME[gmb.state](t)}</Badge>
          </>
        )}
        <CategoryChip gmb={gmb} />
        {archive?.rating != null && (
          <span className="flex items-center gap-1 text-sm text-ink tabular-nums">
            <Star aria-hidden className="size-3.5 fill-current" />
            {archive.rating.toFixed(1)}
            {archive.reviews !== null && <span className="text-ink-soft">({archive.reviews})</span>}
          </span>
        )}
        {archive && <LiveReviews days={archive.live_30d} />}
        {/* those tabs lead with it */}
        {k.tab !== "verification" && k.tab !== "appeal" && <StateNote gmb={gmb.id} />}
        <span className="flex-1" />
        {gmb.place_id !== null && (
          <a href={`https://www.google.com/maps/place/?q=place_id:${gmb.place_id}`} target="_blank" rel="noreferrer" className="flex items-center gap-1 text-xs text-ink-soft hover:text-ink">
            {t(windowKeys.header.maps, "Maps")}
            <ExternalLink aria-hidden className="size-3" />
          </a>
        )}
        <InViewPager k={k} />
      </div>
      <p className="flex min-w-0 flex-wrap items-center gap-x-2 text-xs text-ink-soft">
        {[
          gmb.address,
          gmb.phone,
          gmb.website !== null ? <Website url={gmb.website} /> : site && t(windowKeys.header.site, "its site"),
          gmb.place_id && <span className="font-mono">{gmb.place_id}</span>,
          gmail?.gmail,
        ]
          .filter(Boolean)
          .flatMap((part, i) => (i === 0 ? [<span key={i}>{part}</span>] : [<span key={`d${i}`}>{dot}</span>, <span key={i}>{part}</span>]))}
      </p>
      <GmbNote key={gmb.id} gmb={gmb.id} />
    </header>
  );
}

/** Its site as written, a top-level domain other than .com marked: those rank weaker. */
function Website({ url }: { url: string }) {
  const t = useT();
  const host = /^(?:[a-z][a-z0-9+.-]*:\/\/)?([^/:?#\s]+)/i.exec(url)?.[1];
  const dot = host?.lastIndexOf(".") ?? -1;
  // free text, not a URL: nothing to mark
  if (host === undefined || dot < 0 || host.slice(dot + 1).toLowerCase() === "com") return <>{url}</>;
  const from = url.indexOf(host) + dot;
  const to = from + host.length - dot;
  return (
    <>
      {url.slice(0, from)}
      <span className="text-accent-warn" title={t(windowKeys.header.notCom, "Not .com: other domains rank weaker")}>
        {url.slice(from, to)}
      </span>
      {url.slice(to)}
    </>
  );
}

/** The latest word on its standing: a move of its state, or Google's mail. */
function StateNote({ gmb }: { gmb: number }) {
  const t = useT();
  const locale = useLocale();
  const word = useLastWord(gmb);
  if (word == null) return null;
  return (
    <span className="min-w-0 truncate text-xs text-ink-soft">
      {"who" in word
        ? t(windowKeys.header.email, "Google: {said} · {ago}", { said: word.summary ?? word.subject ?? t(windowKeys.log.noSubject, "(no subject)"), ago: ago(word.at, locale) })
        : t(windowKeys.header.moved, "{state} {ago}", { state: STATE_NAME[word.to](t), ago: ago(word.at, locale) })}
    </span>
  );
}

/** The GBPs in the map's view, in the outline's order: the one before and after this. */
function InViewPager({ k }: { k: Key }) {
  const t = useT();
  const inView = useOnMap((s) => s.inView);
  const gmails = useGmails();
  if (inView === null || gmails.status !== "ok") return null;
  const ids = narrowed(gmails.data, null, "")
    .map((l) => l.gmb.id)
    .filter((id) => inView.has(id));
  const at = ids.indexOf(k.gmb);
  if (at === -1 || ids.length < 2) return null;
  const go = (step: number) => openWindow({ ...k, gmb: ids[(at + step + ids.length) % ids.length]! });
  return (
    <span className="flex items-center text-xs text-ink-soft tabular-nums">
      <Button variant="ghost" size="xs" icon aria-label={t(windowKeys.header.previous, "Previous in view")} onClick={() => go(-1)}>
        <ChevronLeft aria-hidden />
      </Button>
      {t(windowKeys.header.inView, "{at}/{n} in view", { at: at + 1, n: ids.length })}
      <Button variant="ghost" size="xs" icon aria-label={t(windowKeys.header.next, "Next in view")} onClick={() => go(1)}>
        <ChevronRight aria-hidden />
      </Button>
    </span>
  );
}

const SHOWN_PHOTOS = 5;

/** What Google shows of it as its last Sync pulled it, then what Google does not hold (15a). */
function Profile({ listed }: { listed: Listed }) {
  const t = useT();
  const locale = useLocale();
  const { gmb, gmail } = listed;
  const { tags } = useGmbTags();
  const site = tags.sites?.get(gmb.id);
  const primary = gmb.country !== null && gmb.google_primary !== null ? <GooglePrimary country={gmb.country.code} id={gmb.google_primary} /> : null;
  const photos = gmb.photos;
  const more = photos.length - SHOWN_PHOTOS;
  return (
    <div className="flex flex-col">
      {photos.length > 0 ? (
        <div className="grid h-44 grid-cols-4 grid-rows-2 gap-1">
          {photos.slice(0, SHOWN_PHOTOS).map((p, i) => (
            <span key={p.id} className={cn("relative overflow-hidden bg-hover", i === 0 && "col-span-2 row-span-2")}>
              {/* eslint-disable-next-line @next/next/no-img-element -- the API's own JPEG, behind the session: nothing for next/image to optimise in an export */}
              <img src={gmbPhotoSrc(gmb.id, p.id)} alt="" loading="lazy" title={p.author ?? undefined} className="size-full object-cover" />
              {i === SHOWN_PHOTOS - 1 && more > 0 && <span className="absolute right-1.5 bottom-1.5 rounded bg-background/80 px-1.5 text-xs text-ink">+{more}</span>}
            </span>
          ))}
        </div>
      ) : (
        <div className="flex h-24 items-center justify-center gap-2 bg-hover/50 text-sm text-ink-soft">
          <ImageIcon aria-hidden className="size-4" />
          {gmb.state === "verified" ? t(windowKeys.profile.noPhotos, "No photos: Sync pulls Google's") : t(windowKeys.profile.offGoogle, "Not on Maps: no photos from Google")}
        </div>
      )}
      {primary !== null && (
        <p className="flex flex-wrap gap-x-2 px-5 pt-3 text-sm text-ink-soft">
          {primary}
          {gmb.trade !== null && gmb.trade !== gmb.google_primary && (
            <span className="text-accent-warn">
              {t(windowKeys.profile.tradeApart, "on Google; its trade here is")} <TradeName gcid={gmb.trade} country={gmb.country?.code ?? null} />
            </span>
          )}
        </p>
      )}
      <Actions listed={listed} />
      <dl className="flex flex-col gap-3 border-t border-border px-5 py-4 text-sm">
        <Fact icon={<MapPin aria-hidden />} value={gmb.address ?? (gmb.location && t(windowKeys.planned, "planned · {at}", { at: `${gmb.location.lat.toFixed(3)}, ${gmb.location.lng.toFixed(3)}` }))} note={[gmb.customers_visit === null ? null : gmb.customers_visit ? t(windowKeys.profile.visit, "customers visit") : t(windowKeys.profile.serviceArea, "service area"), gmb.location && (gmb.location.placed ? t(windowKeys.profile.pinByHand, "pin placed by hand") : t(windowKeys.profile.pinGoogle, "pin from Google"))]} />
        {gmb.hours.length > 0 && (
          <Fact
            icon={<CalendarClock aria-hidden />}
            value={
              <details>
                <summary className="cursor-pointer">{t(windowKeys.profile.hours, "Hours")}</summary>
                {gmb.hours.map((h) => (
                  <p key={h} className="text-ink-soft">
                    {h}
                  </p>
                ))}
              </details>
            }
          />
        )}
        <Fact icon={<Phone aria-hidden />} value={gmb.phone && <a href={`tel:${gmb.phone}`}>{gmb.phone}</a>} />
        <Fact
          icon={<Globe aria-hidden />}
          value={gmb.website && <Website url={gmb.website} />}
          note={[site && t(windowKeys.profile.site, "its site · {n} leads in 7 days", { n: site.leads_7d })]}
          action={gmb.website !== null && /^https?:\/\//.test(gmb.website) && <a href={gmb.website} target="_blank" rel="noreferrer" className="flex items-center gap-1 text-xs text-ink-soft hover:text-ink">{t(windowKeys.profile.openSite, "Open")}<ExternalLink aria-hidden className="size-3" /></a>}
        />
        <Fact icon={<Hash aria-hidden />} value={gmb.place_id && <span className="font-mono text-xs">{gmb.place_id}</span>} action={gmb.place_id && <CopyButton text={gmb.place_id} />} />
      </dl>
      <dl className="flex flex-col gap-3 border-t border-border px-5 py-4 text-sm">
        <dt className="font-mono text-xs text-ink-soft uppercase">
          {t(windowKeys.profile.ours, "Ours")} <span className="normal-case text-ink-faint">{t(windowKeys.profile.ours.what, "what Google does not hold")}</span>
        </dt>
        <Fact icon={<Mail aria-hidden />} value={gmail?.gmail ?? t(windowKeys.profile.noGmail, "No gmail yet")} action={gmail && <Go label={t(windowKeys.profile.connections, "Connections")} onClick={() => openWindow({ kind: "account", gmail: gmail.id, tab: "connections" })} />} />
        {gmail && <Fact icon={<UserCog aria-hidden />} value={<RoleEditor gmb={gmb} gmail={gmail} />} />}
        <Fact icon={<Tag aria-hidden />} value={<CategoryChip gmb={gmb} />} />
        {gmail && gmb.trade !== null && gmb.country !== null && (
          <Fact
            icon={<Store aria-hidden />}
            value={<BrandEditor gmb={gmb} gmail={gmail.id} trade={gmb.trade} country={gmb.country.code} />}
            action={gmb.brand_id !== null && <Go label={t(windowKeys.profile.brand, "Brand")} onClick={() => openWindow({ kind: "brand", brand: gmb.brand_id! })} />}
          />
        )}
        <Fact icon={<History aria-hidden />} value={t(windowKeys.profile.added, "Added {at}", { at: formatDateTime(gmb.created_at, locale) })} note={[gmb.synced_at !== null && t(windowKeys.profile.synced, "synced from Google {ago}", { ago: ago(gmb.synced_at, locale) })]} />
      </dl>
    </div>
  );
}

/** Its brand: one of its gmail's in its category, or none; a new one is made under both. */
function BrandEditor({ gmb, gmail, trade, country }: { gmb: Gmb; gmail: number; trade: string; country: Country }) {
  const t = useT();
  const gmails = useGmails();
  const brands = useBrands();
  const [adding, setAdding] = useState(false);
  const fits = brands.status === "ok" ? brands.data.filter((b) => b.gmail_id === gmail && b.trade === trade && b.country === country) : [];
  const give = async (brand: number | null) => {
    try {
      await ok(api.PUT("/gmbs/brand", { body: { gmbs: [gmb.id], brand } }));
      gmails.reload();
      brands.reload();
    } catch (e) {
      notifyFailure(e, t);
    }
  };
  if (adding)
    return (
      <NewBrand
        gmail={gmail}
        trade={trade}
        country={country}
        onDone={(added) => {
          setAdding(false);
          if (added !== null) void give(added.id);
        }}
      />
    );
  return (
    <NativeSelect
      size="sm"
      wrapperClassName="w-64"
      aria-label={t(windowKeys.profile.brand, "Brand")}
      value={gmb.brand_id ?? ""}
      onChange={(e) => (e.target.value === "new" ? setAdding(true) : void give(e.target.value === "" ? null : Number(e.target.value)))}
    >
      <NativeSelectOption value="">{t(windowKeys.profile.noBrand, "No brand: no logo, no kit photos")}</NativeSelectOption>
      {fits.map((b) => (
        <NativeSelectOption key={b.id} value={b.id}>
          {b.name}
        </NativeSelectOption>
      ))}
      <NativeSelectOption value="new">{t(windowKeys.profile.newBrand, "New brand…")}</NativeSelectOption>
    </NativeSelect>
  );
}

/** Its gmail's role on it; a manager's owner gmail beside, for reference. A gmail usually owns up to 3 GBPs and manages up to 6. */
function RoleEditor({ gmb, gmail }: { gmb: Gmb; gmail: Gmail }) {
  const t = useT();
  const gmails = useGmails();
  const save = async (edit: GmbEdit) => {
    try {
      await ok(api.PATCH("/gmbs/{id}", { params: { path: { id: gmb.id } }, body: edit }));
      gmails.reload();
    } catch (e) {
      notifyFailure(e, t);
    }
  };
  const held = gmails.status === "ok" ? under(gmails.data, gmail.id) : [];
  const count = (r: GbpRole) => held.filter((b) => b.role === r).length;
  return (
    <span className="flex flex-col gap-2">
      <NativeSelect
        size="sm"
        wrapperClassName="w-32"
        aria-label={t(windowKeys.profile.role, "Role of {gmail} on it", { gmail: gmail.gmail })}
        title={t(windowKeys.profile.role.hint, "{gmail} owns {owned} of usually up to 3 GBPs, manages {managed} of 6", { gmail: gmail.gmail, owned: count("owner"), managed: count("manager") })}
        value={gmb.role ?? ""}
        onChange={(e) => void save({ role: e.target.value === "" ? null : (e.target.value as GbpRole) })}
      >
        <NativeSelectOption value="">{t(windowKeys.profile.role.pick, "No role")}</NativeSelectOption>
        {gbpRoleValues.map((r) => (
          <NativeSelectOption key={r} value={r}>
            {ROLE_NAME[r](t)}
          </NativeSelectOption>
        ))}
      </NativeSelect>
      {gmb.role === "manager" && <TextEditor key={gmb.owner_gmail} value={gmb.owner_gmail} type="email" label={t(windowKeys.profile.ownerGmail, "Owner gmail")} onSave={(v) => save({ owner_gmail: v })} />}
    </span>
  );
}

function Fact({ icon, value, note = [], action }: { icon: ReactNode; value: ReactNode; note?: readonly (string | false | null | undefined)[]; action?: ReactNode }) {
  if (value === null || value === undefined || value === "") return null;
  const said = note.filter(Boolean);
  return (
    <div className="flex items-start gap-3 [&_svg]:size-4">
      <dt className="mt-0.5 shrink-0 text-ink-soft">{icon}</dt>
      <dd className="flex min-w-0 flex-1 flex-col gap-0.5 text-ink">
        <span className="min-w-0 break-words">{value}</span>
        {said.length > 0 && <span className="text-xs text-ink-soft">{said.join(" · ")}</span>}
      </dd>
      {action}
    </div>
  );
}

function Go({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className="shrink-0 rounded text-xs text-ink-soft outline-none hover:text-ink focus-visible:ring-2 focus-visible:ring-ring">
      {label} →
    </button>
  );
}

function CopyButton({ text }: { text: string }) {
  const t = useT();
  const button = useButtonSize();
  return (
    <Button variant="ghost" size={button("sm")} icon aria-label={t(windowKeys.profile.copy, "Copy")} title={t(windowKeys.profile.copy, "Copy")} onClick={() => void navigator.clipboard.writeText(text).then(() => toast(t(windowKeys.profile.copied, "Copied")))}>
      <Copy aria-hidden />
    </Button>
  );
}

/** Google's primary category in the reader's language, once the country's list is read. */
function GooglePrimary({ country, id }: { country: Country; id: string }) {
  const locale = useLocale();
  const list = useGoogleList(country);
  if (list.status !== "ok") return null;
  const g = list.data.find((c) => c.id === id);
  if (g === undefined) throw new Error(`${id} is not among ${country}'s Google categories`);
  return <>{googleName(g, locale)}</>;
}

/** Google's row of buttons, as the conductor's: the archive's reviews, its browser, Sync, its review kit, Maps. */
function Actions({ listed: { gmb, gmail } }: { listed: Listed }) {
  const t = useT();
  const locale = useLocale();
  const { tags } = useGmbTags();
  const archive = tags.archive?.get(gmb.id);
  const held = useTokens();
  const spend = useSpendConfirm();
  const { reload } = useGmails();
  const prices = held.status === "ok" ? held.data.prices : null;
  const [profilePrice, photoPrice] = [prices?.["places.profile"], prices?.["places.photo"]];
  // up to 10 photos: Google says how many only once asked
  const syncCost = profilePrice === undefined || photoPrice === undefined ? undefined : profilePrice + 10 * photoPrice;
  const [syncing, setSyncing] = useState(false);
  const sync = () =>
    void spend.ask(syncCost, async () => {
      setSyncing(true);
      try {
        const synced = await syncGmb(gmb);
        toast(t(gmbsKeys.sync.done, "{name} synced from Google", { name: synced.name }));
      } catch (e) {
        notifyFailure(e, t);
      } finally {
        setSyncing(false);
      }
      reload();
    });
  const item = "flex w-20 flex-col items-center gap-1 rounded-md py-1 text-center text-xs text-ink outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50 disabled:hover:bg-transparent";
  const disc = "flex size-10 items-center justify-center rounded-full border border-border [&_svg]:size-4";
  const sub = "max-w-full truncate text-xs text-ink-soft";
  return (
    <div className="flex flex-wrap justify-around gap-1 px-3 py-3">
      {spend.dialog}
      <ViewLink to={{ view: "review_archive.mine.gmb", params: { gmb: gmb.id } }} className={item}>
        <span className={disc}>
          <Star aria-hidden />
        </span>
        {t(windowKeys.profile.reviews, "Reviews")}
        {archive && archive.suspended > 0 && <span className={sub}>{t(gmbsKeys.tag.suspended, "{n} reviews suspended", { n: archive.suspended })}</span>}
      </ViewLink>
      {gmb.tabs.some((x) => x.tab === "browser") && (
        <button type="button" className={item} onClick={() => openWindow({ kind: "gbp", gmb: gmb.id, tab: "browser" })}>
          <span className={disc}>
            <MonitorSmartphone aria-hidden />
          </span>
          {t(windowKeys.tab.browser, "Browser")}
          {gmail && <span className={sub}>{gmail.gmail}</span>}
        </button>
      )}
      {gmb.state === "verified" && (
        <button type="button" className={item} disabled={syncing} onClick={sync} title={syncCost === undefined ? undefined : t(windowKeys.profile.syncCost, "up to {n} tokens", { n: syncCost })}>
          <span className={disc}>
            <RefreshCw aria-hidden className={cn(syncing && "animate-spin")} />
          </span>
          {t(windowKeys.profile.sync, "Sync")}
          {gmb.synced_at !== null && <span className={sub}>{ago(gmb.synced_at, locale)}</span>}
        </button>
      )}
      <KitsOf gmb={gmb.id} className={item} disc={disc} sub={sub} />
      {gmb.place_id !== null && (
        <a href={`https://www.google.com/maps/place/?q=place_id:${gmb.place_id}`} target="_blank" rel="noreferrer" className={item}>
          <span className={disc}>
            <ExternalLink aria-hidden />
          </span>
          {t(windowKeys.profile.onGoogle, "On Google")}
        </a>
      )}
    </div>
  );
}

/** A button for each review kit the GBP is in. */
function KitsOf({ gmb, ...look }: { gmb: number; className: string; disc: string; sub: string }) {
  const kits = useResource(api, "/kits");
  if (kits.status !== "ok") return null;
  return kits.data.kits.map((k) => <KitOf key={k.slug} slug={k.slug} name={k.name} gmb={gmb} {...look} />);
}

function KitOf({ slug, name, gmb, className, disc, sub }: { slug: string; name: string; gmb: number; className: string; disc: string; sub: string }) {
  const t = useT();
  const kit = useResource(api, "/kits/{slug}", { params: { path: { slug }, query: { since: 0 } } }); // its members only: any period
  if (kit.status !== "ok" || !kit.data.gmbs.some((g) => g.id === gmb)) return null;
  return (
    <button type="button" className={className} onClick={() => openWindow({ kind: "kit", at: { kit: slug, gmb } })}>
      <span className={disc}>
        <QrCode aria-hidden />
      </span>
      {t(windowKeys.profile.kit, "Review kit")}
      <span className={sub}>{name}</span>
    </button>
  );
}

