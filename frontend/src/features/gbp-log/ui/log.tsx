"use client";

import { type Resource, useResource } from "@evinvest/api/react";
import { Button, Count, Skeleton, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { ExternalLink, Globe, ImageIcon, Mail, MonitorSmartphone, Pencil, RefreshCw, ShieldAlert, ShieldCheck, Star, Tag, Video } from "lucide-react";
import { type ReactNode, type RefObject, useEffect, useRef, useState } from "react";

import { STATE_NAME, useGmails, windowKeys } from "@/entities/gmb";
import { sentBy, useOpenThread } from "@/entities/mail";
import { type Failure, api, ok, reviewArchive } from "@/shared/api";
import type { Changed, Gmb, GoogleStanding as Standing, LogDto, LoggedDto, Tier, WatchRead, WatchVia as Via } from "@/shared/api/schema";
import type { GmbEvent, GmbEvents } from "@/shared/api/services/review_archive";
import { type T, useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { ViewLink, useAt } from "@/shared/lib/location";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";

type Field = Changed["field"];

/** The log's chips: what an event is about. */
type Topic = "reviews" | "verification" | "google" | "emails" | "edits" | "syncs";
const TOPICS: readonly Topic[] = ["reviews", "verification", "google", "emails", "edits", "syncs"];
const TOPIC_NAME = {
  reviews: (t) => t(windowKeys.log.reviews, "Reviews"),
  verification: (t) => t(windowKeys.log.verification, "Verification"),
  google: (t) => t(windowKeys.log.google, "Google"),
  emails: (t) => t(windowKeys.log.emails, "Emails"),
  edits: (t) => t(windowKeys.log.edits, "Edits"),
  syncs: (t) => t(windowKeys.log.syncs, "Syncs"),
} satisfies Record<Topic, (t: T) => string>;

/** One line of the log, from either source: the conductor's own, or the archive's. */
type Line = { at: string; topic: Topic; key: string; gmb: number | null } & ({ ours: LoggedDto } | { archive: GmbEvent });

function topicOfOurs(e: LoggedDto): Topic {
  switch (e.kind) {
    case "synced":
      return "syncs";
    case "google_changed":
      return "google";
    case "state":
    case "standing":
    case "launched":
    case "stopped":
    case "film":
      return "verification";
    case "email":
      return "emails";
    case "added":
    case "edited":
    case "gmail":
    case "trade":
    case "brand":
    case "switched":
    case "removed":
    case "restored":
      return "edits";
  }
}

/** A source's pages, newest first: the first read live, older ones as asked. */
function usePaged<P extends { next: unknown }>(first: P | null, more: (next: NonNullable<P["next"]>) => Promise<P>) {
  const [older, setOlder] = useState<P[]>([]);
  const last = older.at(-1) ?? first;
  const next = last === null ? null : (last.next as P["next"] | null);
  return {
    pages: first === null ? [] : [first, ...older],
    next: next ?? null,
    more: async () => {
      if (next === null || next === undefined) throw new Error("no older page");
      setOlder([...older, await more(next as NonNullable<P["next"]>)]);
    },
  };
}

type Paged<P> = Resource<P, Failure> & { reload: () => void };

/** What happened to GBP `gmb` (15b): the conductor's log and the review archive's events. */
export function GbpLog({ gmb }: { gmb: number }) {
  const ours = useResource(api, "/gmbs/{id}/log", { params: { path: { id: gmb } } });
  const theirs = useResource(reviewArchive, "/me/events", { params: { query: { gmbs: String(gmb) } } });
  // a GBP the archive was never told of (a draft, one with no place) has no events there
  const known = !(theirs.status === "error" && theirs.failure.code === "not_found");
  return (
    <Log
      head={<Watched gmb={gmb} />}
      ours={ours}
      olderOurs={(before) => ok(api.GET("/gmbs/{id}/log", { params: { path: { id: gmb }, query: { before } } }))}
      theirs={known ? theirs : null}
      olderTheirs={(before) => ok(reviewArchive.GET("/me/events", { params: { query: { gmbs: String(gmb), before } } }))}
      of={null}
    />
  );
}

/** What Google showed of GBP `gmb` when each source last read it. */
function Watched({ gmb }: { gmb: number }) {
  const t = useT();
  const locale = useLocale();
  const watch = useResource(api, "/gmbs/{id}/watch", { params: { path: { id: gmb } } });
  if (watch.status === "loading") return <Skeleton className="mx-4 mt-3 h-4 w-2/3" />;
  if (watch.status === "error")
    return (
      <div className="px-4 pt-3">
        <ErrorState failure={watch.failure} onRetry={watch.reload} />
      </div>
    );
  const { walk, business, business_error } = watch.data;
  const read = (r: WatchRead) => t(windowKeys.log.watch.read, "{standing}, read {at}", { standing: STANDING[r.standing](t), at: formatDateTime(r.read_at, locale) });
  return (
    <div className="flex flex-col gap-0.5 px-4 pt-3 text-xs text-ink-soft">
      <p>{t(windowKeys.log.watch.walk, "Maps: {said}", { said: walk === null ? t(windowKeys.log.watch.notWalked, "not read yet: its Maps listing is read once it is verified") : read(walk) })}</p>
      <p className={cn(business_error !== null && "text-accent-error")}>
        {t(windowKeys.log.watch.business, "Business Profile: {said}", {
          said: business_error ?? (business === null ? t(windowKeys.log.watch.notGranted, "not read, its gmail's grant has not answered (Connections)") : read(business)),
        })}
      </p>
    </div>
  );
}

/** What happened to GBPs `gmbs`, newest first, each line naming its GBP. */
export function FleetLog({ gmbs }: { gmbs: readonly Gmb[] }) {
  const named = gmbs.map((g) => g.id).join(",");
  const ours = useResource(api, "/gmbs/log", { params: { query: { gmbs: named } } });
  // the archive refuses a GBP it was never told of: its events are every GBP's, kept to these as read
  const theirs = useResource(reviewArchive, "/me/events");
  return (
    <Log
      ours={ours}
      olderOurs={(before) => ok(api.GET("/gmbs/log", { params: { query: { gmbs: named, before } } }))}
      theirs={theirs}
      olderTheirs={(before) => ok(reviewArchive.GET("/me/events", { params: { query: { before } } }))}
      of={new Map(gmbs.map((g) => [g.id, g]))}
    />
  );
}

/**
 * Both sources merged by time on the page, each paged back on its own; shown down to where both are read, so neither leaves
 * a gap. `of`: the GBPs a line may be of, each line naming its own; `null`, one GBP's alone.
 */
function Log({
  head,
  ours,
  olderOurs,
  theirs,
  olderTheirs,
  of,
}: {
  head?: ReactNode;
  ours: Paged<LogDto>;
  olderOurs: (before: number) => Promise<LogDto>;
  theirs: Paged<GmbEvents> | null;
  olderTheirs: (before: string) => Promise<GmbEvents>;
  of: ReadonlyMap<number, Gmb> | null;
}) {
  const t = useT();
  const locale = useLocale();
  const oursPaged = usePaged<LogDto>(ours.status === "ok" ? ours.data : null, olderOurs);
  const theirsPaged = usePaged<GmbEvents>(theirs?.status === "ok" ? theirs.data : null, olderTheirs);
  const [topic, setTopic] = useState<Topic | null>(null);
  const [busy, setBusy] = useState(false);
  const at = useAt();
  const focus = at.view === "gbp" || at.view === "home" ? (at.params.log_at ?? null) : null;
  const box = useRef<HTMLDivElement>(null);
  if (ours.status === "loading" || theirs?.status === "loading") return <Skeleton className="m-4 h-64" />;
  if (ours.status === "error")
    return (
      <div className="p-4">
        <ErrorState failure={ours.failure} onRetry={ours.reload} />
      </div>
    );
  if (theirs?.status === "error")
    return (
      <div className="p-4">
        <ErrorState failure={theirs.failure} onRetry={theirs.reload} />
      </div>
    );
  const archive = theirs !== null;
  const lines: Line[] = [
    ...oursPaged.pages.flatMap((p) => p.events.map((e): Line => ({ at: e.at, topic: topicOfOurs(e), key: `c${e.id}`, gmb: e.gmb_id, ours: e }))),
    ...theirsPaged.pages.flatMap((p) => p.events.filter((e) => of === null || of.has(e.gmb)).map((e, i): Line => ({ at: e.at, topic: "reviews", key: `a${e.gmb}${e.at}${i}${e.kind}`, gmb: e.gmb, archive: e }))),
  ].sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
  // what a source with older pages has not read yet may sit above another's oldest
  const horizons = [
    oursPaged.next !== null && oursPaged.pages.flatMap((p) => p.events).at(-1)?.at,
    archive && theirsPaged.next !== null && theirsPaged.pages.flatMap((p) => p.events).at(-1)?.at,
  ].filter((h): h is string => typeof h === "string");
  const cut = horizons.length === 0 ? null : Math.max(...horizons.map(Date.parse));
  const read = cut === null ? lines : lines.filter((l) => Date.parse(l.at) >= cut);
  const shown = topic === null ? read : read.filter((l) => l.topic === topic);
  const days = new Map<string, Line[]>();
  for (const l of shown) {
    const day = new Date(l.at).toLocaleDateString(locale, { day: "numeric", month: "short", year: "numeric" });
    days.set(day, [...(days.get(day) ?? []), l]);
  }
  const older = oursPaged.next !== null || (archive && theirsPaged.next !== null);
  const more = async () => {
    setBusy(true);
    try {
      // the source whose horizon is the cut reads back first
      await Promise.all([oursPaged.next !== null ? oursPaged.more() : null, archive && theirsPaged.next !== null ? theirsPaged.more() : null]);
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
    }
  };
  // newest first: the first line at or before it is the one it names
  const target = focus === null ? undefined : shown.find((l) => Date.parse(l.at) <= Date.parse(focus))?.key;
  return (
    <div ref={box} className="flex flex-col">
      {focus !== null && <Reach key={focus} box={box} target={target ?? null} more={target === undefined && older && !busy ? more : null} />}
      {head}
      <div className="flex overflow-x-auto border-b border-border px-4 py-3">
        <ToggleGroup type="single" variant="outline" size="xs" value={topic ?? "all"} onValueChange={(v) => v !== "" && setTopic(v === "all" ? null : (v as Topic))}>
          <ToggleGroupItem value="all">
            {t(windowKeys.log.all, "All")} <Count count={read.length} />
          </ToggleGroupItem>
          {TOPICS.map((k) => (
            <ToggleGroupItem key={k} value={k}>
              {TOPIC_NAME[k](t)} <Count count={read.filter((l) => l.topic === k).length} />
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </div>
      {shown.length === 0 && <p className="px-5 py-6 text-sm text-ink-soft">{topic === "emails" ? t(windowKeys.log.noEmails, "No emails with Google: they are read from the gmail's inbox once its IMAP is set.") : t(windowKeys.log.none, "Nothing logged yet.")}</p>}
      {[...days].map(([day, ls]) => (
        <section key={day} className="flex flex-col px-4 pt-4">
          <h4 className="pb-2 font-mono text-xs text-ink-soft uppercase">{day}</h4>
          <ol className="flex flex-col gap-3">
            {ls.map((l) => (
              <li key={l.key} data-line={l.key} className={cn("flex items-start gap-3", l.key === target && "-mx-2 rounded-md bg-hover px-2 py-1")}>
                <time dateTime={l.at} className="w-10 shrink-0 pt-0.5 font-mono text-xs text-ink-soft tabular-nums">
                  {new Date(l.at).toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })}
                </time>
                <div className="flex min-w-0 flex-1 flex-col gap-1">
                  {of !== null && l.gmb !== null && <GbpOf gmb={of.get(l.gmb)} id={l.gmb} />}
                  <div className="flex items-start gap-3">{"ours" in l ? <Ours e={l.ours} /> : <Archive e={l.archive} />}</div>
                </div>
              </li>
            ))}
          </ol>
        </section>
      ))}
      {older && (
        <Button variant="link" size="sm" className="my-2 self-center" disabled={busy} onClick={() => void more()}>
          {t(windowKeys.log.earlier, "Earlier ↓")}
        </Button>
      )}
    </div>
  );
}

/** Reads older pages back until `target`'s line is read, then scrolls it into view, once. */
function Reach({ box, target, more }: { box: RefObject<HTMLDivElement | null>; target: string | null; more: (() => Promise<void>) | null }) {
  const done = useRef(false);
  useEffect(() => {
    if (done.current) return;
    if (target === null) return void more?.();
    done.current = true;
    const line = box.current!.querySelector(`[data-line="${CSS.escape(target)}"]`);
    if (line === null) throw new Error(`log line ${target} is shown, yet not drawn`);
    line.scrollIntoView({ block: "center" });
  });
  return null;
}

function Mark({ icon, tone }: { icon: ReactNode; tone: "info" | "warn" | "error" | "positive" | "muted" }) {
  const tones = { info: "bg-accent-info/15 text-accent-info", warn: "bg-accent-warn/15 text-accent-warn", error: "bg-accent-error/15 text-accent-error", positive: "bg-positive/15 text-positive", muted: "bg-hover text-ink-soft" };
  return <span className={cn("flex size-6 shrink-0 items-center justify-center rounded-full [&_svg]:size-3.5", tones[tone])}>{icon}</span>;
}

function Row({ mark, title, detail, children }: { mark: ReactNode; title: ReactNode; detail?: ReactNode; children?: ReactNode }) {
  return (
    <>
      {mark}
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <p className="text-sm text-ink">{title}</p>
        {detail && <p className="text-xs text-ink-soft">{detail}</p>}
        {children}
      </div>
    </>
  );
}

const FIELD = {
  name: (t) => t(windowKeys.log.field.name, "name"),
  place_id: (t) => t(windowKeys.log.field.placeId, "place id"),
  address: (t) => t(windowKeys.log.field.address, "address"),
  phone: (t) => t(windowKeys.log.field.phone, "phone"),
  website: (t) => t(windowKeys.log.field.website, "website"),
  hours: (t) => t(windowKeys.log.field.hours, "hours"),
  google_primary: (t) => t(windowKeys.log.field.googlePrimary, "Google category"),
  country: (t) => t(windowKeys.log.field.country, "country"),
  point: (t) => t(windowKeys.log.field.point, "point"),
  photos: (t) => t(windowKeys.log.field.photos, "photos"),
  areas: (t) => t(windowKeys.log.field.areas, "service areas"),
  hidden_address: (t) => t(windowKeys.log.field.hiddenAddress, "hidden address"),
  customers_visit: (t) => t(windowKeys.log.field.customersVisit, "customers visit"),
  spots: (t) => t(windowKeys.log.field.spots, "spots"),
  role: (t) => t(windowKeys.log.field.role, "role"),
  owner_gmail: (t) => t(windowKeys.log.field.ownerGmail, "owner gmail"),
  category: (t) => t(windowKeys.log.field.category, "category"),
  categories: (t) => t(windowKeys.log.field.categories, "other categories"),
  description: (t) => t(windowKeys.log.field.description, "description"),
} satisfies Record<Field, (t: T) => string>;
const FIELD_NAME = (t: T, field: Field): string => FIELD[field](t);

const TIER_TONE = { info: "positive", important: "warn", urgent: "error" } as const satisfies Record<Tier, "positive" | "warn" | "error">;

const STANDING = {
  live: (t) => t(windowKeys.log.standing.live, "live"),
  pending: (t) => t(windowKeys.log.standing.pending, "verification pending"),
  unverified: (t) => t(windowKeys.log.standing.unverified, "unverified"),
  conflict: (t) => t(windowKeys.log.standing.conflict, "claimed by another account"),
  suspended: (t) => t(windowKeys.log.standing.suspended, "suspended"),
  disabled: (t) => t(windowKeys.log.standing.disabled, "disabled"),
  unlisted: (t) => t(windowKeys.log.standing.unlisted, "not among its gmail's locations"),
  off_maps: (t) => t(windowKeys.log.standing.offMaps, "off Maps"),
  closed_temporarily: (t) => t(windowKeys.log.standing.closedTemporarily, "temporarily closed"),
  closed_permanently: (t) => t(windowKeys.log.standing.closedPermanently, "permanently closed"),
} satisfies Record<Standing, (t: T) => string>;

const VIA = {
  walk: (t) => t(windowKeys.log.via.walk, "read on Maps"),
  business: (t) => t(windowKeys.log.via.business, "read on its Business Profile"),
} satisfies Record<Via, (t: T) => string>;

function shownValue(v: unknown): string {
  if (v === null) return "—";
  if (typeof v === "string") return v;
  return JSON.stringify(v);
}

function Ours({ e }: { e: LoggedDto }) {
  const t = useT();
  const gmails = useGmails();
  const gmail = gmails.status === "ok" ? (gmails.data.gmails.find((g) => g.id === e.gmail_id)?.gmail ?? null) : null;
  const by = e.by === null ? t(windowKeys.log.byGoogle, "by Google, or a run") : t(windowKeys.log.by, "by {name}", { name: e.by });
  const gmailNote = e.of_gmail ? t(windowKeys.log.ofGmail, "the gmail's, {gmail}", { gmail: gmail ?? "" }) : null;
  switch (e.kind) {
    case "added":
      return <Row mark={<Mark tone="info" icon={<Pencil />} />} title={t(windowKeys.log.added, "Added as {state}", { state: STATE_NAME[e.state](t) })} detail={by} />;
    case "state":
      return <Row mark={<Mark tone={e.to === "suspended" ? "error" : e.to === "verified" ? "positive" : "info"} icon={e.to === "suspended" ? <ShieldAlert /> : <ShieldCheck />} />} title={`${STATE_NAME[e.from](t)} → ${STATE_NAME[e.to](t)}`} detail={by} />;
    case "standing": {
      if (e.tier === null) throw new Error("a move of its standing is told at a tier");
      return (
        <Row
          mark={<Mark tone={TIER_TONE[e.tier]} icon={e.tier === "urgent" ? <ShieldAlert /> : <ShieldCheck />} />}
          title={e.from === null ? t(windowKeys.log.standingFirst, "On Google, first read: {to}", { to: STANDING[e.to](t) }) : t(windowKeys.log.standingMoved, "On Google: {from} → {to}", { from: STANDING[e.from](t), to: STANDING[e.to](t) })}
          detail={VIA[e.via](t)}
        />
      );
    }
    case "edited":
    case "synced":
    case "google_changed":
      return (
        <Row
          mark={<Mark tone={e.kind === "google_changed" ? "warn" : "muted"} icon={e.kind === "synced" ? <RefreshCw /> : e.kind === "google_changed" ? <Globe /> : <Pencil />} />}
          title={
            e.kind === "google_changed"
              ? t(windowKeys.log.googleChanged, "Google changed: {fields}", { fields: e.changes.map((c) => FIELD_NAME(t, c.field)).join(", ") })
              : e.kind === "synced"
                ? e.changes.length === 0
                  ? t(windowKeys.log.syncedSame, "Sync: nothing changed on Google")
                  : t(windowKeys.log.synced, "Sync: {n} fields changed on Google", { n: e.changes.length })
                : t(windowKeys.log.edited, "Edited: {fields}", { fields: e.changes.map((c) => FIELD_NAME(t, c.field)).join(", ") })
          }
          detail={e.kind === "google_changed" ? VIA[e.via](t) : by}
        >
          {e.changes.length > 0 && (
            <div className="mt-1 flex flex-col gap-0.5 rounded-panel bg-muted px-2 py-1.5 font-mono text-xs">
              {e.changes.map((c) => (
                <p key={c.field} className="break-words">
                  <span className="text-ink-soft">{FIELD_NAME(t, c.field)}</span> <span className="text-accent-error">{shownValue(c.from)}</span> → <span className="text-positive">{shownValue(c.to)}</span>
                </p>
              ))}
            </div>
          )}
        </Row>
      );
    case "gmail":
      return <Row mark={<Mark tone="info" icon={<Mail />} />} title={t(windowKeys.log.gmail, "Moved to another gmail")} detail={by} />;
    case "trade":
      return <Row mark={<Mark tone="info" icon={<Tag />} />} title={e.to === null ? t(windowKeys.log.tradeGone, "Its trade taken away") : t(windowKeys.log.trade, "Given another trade")} detail={by} />;
    case "brand":
      return <Row mark={<Mark tone="info" icon={<ImageIcon />} />} title={e.to === null ? t(windowKeys.log.brandGone, "Its brand dropped") : t(windowKeys.log.brand, "Given a brand")} detail={by} />;
    case "film":
      return <Row mark={<Mark tone="muted" icon={<Video />} />} title={e.film === null ? t(windowKeys.log.filmCleared, "Film cleared") : t(windowKeys.log.film, "Film recorded by hand")} detail={[e.film, by].filter(Boolean).join(" · ")} />;
    case "switched":
      return <Row mark={<Mark tone="muted" icon={<Pencil />} />} title={e.on ? t(windowKeys.log.on, "Switched on") : t(windowKeys.log.off, "Switched off")} detail={by} />;
    case "removed":
      return <Row mark={<Mark tone="error" icon={<Pencil />} />} title={t(windowKeys.log.removed, "Removed to the trash")} detail={by} />;
    case "restored":
      return <Row mark={<Mark tone="positive" icon={<Pencil />} />} title={t(windowKeys.log.restored, "Restored from the trash")} detail={by} />;
    case "launched":
      return <Row mark={<Mark tone="info" icon={<MonitorSmartphone />} />} title={e.film ? t(windowKeys.log.launchedFilm, "Browser launched, playing its film") : t(windowKeys.log.launched, "Browser launched")} detail={[gmailNote, by].filter(Boolean).join(" · ")} />;
    case "stopped":
      return <Row mark={<Mark tone="muted" icon={<MonitorSmartphone />} />} title={t(windowKeys.log.stopped, "Browser stopped")} detail={[gmailNote, by].filter(Boolean).join(" · ")} />;
    case "email":
      return <Email e={e} gmail={gmail} />;
  }
}

function Email({ e, gmail }: { e: Extract<LoggedDto, { kind: "email" }>; gmail: string | null }) {
  const t = useT();
  const locale = useLocale();
  const thread = useOpenThread();
  const who = e.counterparts.join(", ");
  const open = () => {
    if (e.gmail_id === null) throw new Error("an email is logged under its gmail");
    void thread.open(e.gmail_id, e.thread);
  };
  return (
    <Row
      mark={<Mark tone="info" icon={<Mail />} />}
      title={e.subject ?? t(windowKeys.log.noSubject, "(no subject)")}
      detail={[e.sent ? t(windowKeys.log.emailTo, "to {who}", { who }) : t(windowKeys.log.emailFrom, "from {who}", { who }), e.sent_by !== null && sentBy(e.sent_by, t), formatDateTime(e.date, locale), e.of_gmail ? t(windowKeys.log.ofGmail, "the gmail's, {gmail}", { gmail: gmail ?? "" }) : null].filter(Boolean).join(" · ")}
    >
      {e.snippet && <p className="line-clamp-2 text-xs text-ink-soft">{e.snippet}</p>}
      <Button variant="link" size="xs" className="self-start" disabled={thread.opening !== null} onClick={open}>
        <ExternalLink aria-hidden />
        {t(windowKeys.log.openThread, "Open thread")}
      </Button>
    </Row>
  );
}

function Archive({ e }: { e: GmbEvent }) {
  const gmb = e.gmb;
  const t = useT();
  const reviews = (
    <Button asChild variant="link" size="xs">
      <ViewLink to={{ view: "review_archive.mine.gmb", params: { gmb } }}>{t(windowKeys.profile.reviews, "Reviews")}</ViewLink>
    </Button>
  );
  if (e.kind === "scan_failed") return <Row mark={<Mark tone="warn" icon={<ShieldAlert />} />} title={t(windowKeys.log.scanFailed, "A scan of its reviews failed")} detail={e.error} />;
  const who = [e.rating !== null && `★${e.rating}`, e.author].filter(Boolean).join(" ");
  const title = {
    appeared: t(windowKeys.log.appeared, "A review on Google"),
    suspended: t(windowKeys.log.suspended, "A 5-star review suspended"),
    removed: t(windowKeys.log.reviewRemoved, "A review removed"),
    returned: t(windowKeys.log.returned, "A review back on Google"),
    reinstatement_set: t(windowKeys.log.reinstatementSet, "Reinstatement asked of Google"),
    reinstatement_cleared: t(windowKeys.log.reinstatementCleared, "Reinstatement withdrawn"),
  }[e.kind];
  const tone = e.kind === "suspended" || e.kind === "removed" ? "error" : e.kind === "appeared" || e.kind === "returned" ? "info" : "warn";
  return (
    <>
      <Row mark={<Mark tone={tone} icon={<Star />} />} title={title} detail={who} />
      {reviews}
    </>
  );
}


/** The GBP a line of many GBPs' is of: its history a click away. */
function GbpOf({ gmb, id }: { gmb: Gmb | undefined; id: number }) {
  return (
    <Button asChild variant="link" size="xs" className="max-w-full self-start">
      <ViewLink to={{ view: "history_gbp", params: { gmb: id } }}>
        <span className="truncate">{gmb?.name ?? `GBP ${id}`}</span>
      </ViewLink>
    </Button>
  );
}
