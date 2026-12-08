"use client";

import { useResource } from "@evinvest/api/react";
import { Badge, Tooltip, TooltipContent, TooltipTrigger, cn } from "@evinvest/uikit";
import { ArrowUp } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { ISSUE_NAME, ISSUE_TONE, ISSUES, type Listed, type Tags, issueOf } from "@/entities/gmb";
import { api } from "@/shared/api";
import type { Area, LatLng } from "@/shared/api/schema";
import { home, useLocale, useT } from "@/shared/i18n";

/** Off-map GBPs of one country this close are one group: a metro's. */
const LINK_KM = 25;
/** From the map's edges: clear of the controls down its right and Google's logo along its bottom. */
const INSET = { top: 12, right: 60, bottom: 36, left: 12 } as const;
const GAP = 6;
const TONES = ["error", "warn", "info"] as const;

type Edge = "top" | "right" | "bottom" | "left";
interface Chip {
  key: string;
  members: Listed[];
  edge: Edge;
  /** Where on the edge, in px from the frame's top or left. */
  along: number;
  /** Towards the group, clockwise from up. */
  deg: number;
}

/** The map moved to show `points`: one, close up. */
export function show(map: google.maps.Map, points: readonly LatLng[]): void {
  if (points.length === 0) throw new Error("shown nothing");
  if (points.length === 1) {
    map.setCenter(points[0]!);
    map.setZoom(14);
    return;
  }
  const bounds = new google.maps.LatLngBounds();
  for (const p of points) bounds.extend(p);
  map.fitBounds(bounds, 48);
}

/** The located GBPs off the map, grouped, as chips on its edges in the direction of each group. */
export function OffMap({ map, located, tags }: { map: google.maps.Map; located: readonly Listed[]; tags: Tags }) {
  const [chips, setChips] = useState<Chip[]>([]);
  const frame = useRef<HTMLDivElement>(null);
  const areas = useResource(api, "/areas");

  useEffect(() => {
    let queued = 0;
    const update = () => {
      queued = 0;
      setChips(chipsOf(map, located));
    };
    const changed = map.addListener("bounds_changed", () => {
      queued ||= requestAnimationFrame(update);
    });
    update();
    return () => {
      changed.remove();
      cancelAnimationFrame(queued);
    };
  }, [map, located]);

  // pushed apart along their edge, once their sizes are known
  useLayoutEffect(() => {
    const box = frame.current;
    if (box === null) throw new Error("OffMap's frame is not rendered");
    const [w, h] = [box.clientWidth, box.clientHeight];
    const els = new Map([...box.querySelectorAll<HTMLElement>("[data-chip]")].map((el) => [el.dataset.chip!, el]));
    for (const edge of ["top", "right", "bottom", "left"] as const) {
      const on = chips.filter((c) => c.edge === edge).sort((a, b) => a.along - b.along);
      const across = edge === "top" || edge === "bottom";
      const size = (c: Chip) => (across ? els.get(c.key)!.offsetWidth : els.get(c.key)!.offsetHeight);
      const [lo, hi] = across ? [INSET.left, w - INSET.right] : [INSET.top, h - INSET.bottom];
      const at = on.map((c) => Math.max(lo + size(c) / 2, Math.min(hi - size(c) / 2, c.along)));
      for (let i = 1; i < on.length; i++) at[i] = Math.max(at[i]!, at[i - 1]! + (size(on[i - 1]!) + size(on[i]!)) / 2 + GAP);
      for (let i = on.length - 1; i >= 0; i--) at[i] = Math.min(at[i]!, i === on.length - 1 ? hi - size(on[i]!) / 2 : at[i + 1]! - (size(on[i]!) + size(on[i + 1]!)) / 2 - GAP);
      on.forEach((c, i) => {
        const s = els.get(c.key)!.style;
        const p = `${at[i]}px`;
        if (across) {
          s.left = p;
          s.top = edge === "top" ? `${INSET.top}px` : `${h - INSET.bottom}px`;
          s.transform = edge === "top" ? "translateX(-50%)" : "translate(-50%, -100%)";
        } else {
          s.top = p;
          s.left = edge === "left" ? `${INSET.left}px` : `${w - INSET.right}px`;
          s.transform = edge === "left" ? "translateY(-50%)" : "translate(-100%, -50%)";
        }
      });
    }
  });

  const shownAreas = areas.status === "ok" ? areas.data.areas : [];
  return (
    <div ref={frame} className="pointer-events-none absolute inset-0 overflow-hidden">
      {chips.map((c) => (
        <OffChip key={c.key} chip={c} name={nameOf(c.members, shownAreas)} tags={tags} onShow={() => show(map, c.members.map((l) => l.gmb.location!))} />
      ))}
    </div>
  );
}

function OffChip({ chip, name, tags, onShow }: { chip: Chip; name: Name; tags: Tags; onShow: () => void }) {
  const t = useT();
  const locale = useLocale();
  const label = name.kind === "text" ? name.text : name.kind === "country" ? (new Intl.DisplayNames([locale], { type: "region" }).of(name.code) ?? name.code) : t(home.offMap.noCountry, "No country");
  const issues = chip.members.map((l) => issueOf(l.gmb, tags));
  const counts = ISSUES.flatMap((i) => {
    const n = issues.filter((x) => x === i).length;
    return n === 0 ? [] : [{ issue: i, n }];
  });
  const worst = TONES.find((tone) => counts.some(({ issue }) => ISSUE_TONE[issue] === tone));
  const flagged = worst === undefined ? 0 : counts.filter(({ issue }) => ISSUE_TONE[issue] === worst).reduce((sum, { n }) => sum + n, 0);
  return (
    <Tooltip>
      <TooltipTrigger
        data-chip={chip.key}
        onClick={onShow}
        aria-label={t(home.offMap.label, "{name}: {n, plural, one {# GBP} other {# GBPs}} off the map, show them", { name: label, n: chip.members.length })}
        className="pointer-events-auto absolute flex max-w-64 items-center gap-1.5 rounded-full border border-border bg-background py-1 pr-1.5 pl-2 text-xs text-ink shadow-overlay outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-ring"
      >
        <ArrowUp aria-hidden className="size-3.5 shrink-0 text-ink-soft" style={{ transform: `rotate(${chip.deg}deg)` }} />
        <span className="truncate">{label}</span>
        <span className="tabular-nums text-ink-soft">{chip.members.length}</span>
        {worst !== undefined && (
          <Badge tone={worst} className="h-4 min-w-4 rounded-full px-1 tabular-nums">
            {flagged}
          </Badge>
        )}
      </TooltipTrigger>
      <TooltipContent className="flex flex-col gap-0.5 text-xs">
        <span className="font-medium">{t(home.offMap.title, "{name} · {n, plural, one {# GBP} other {# GBPs}}", { name: label, n: chip.members.length })}</span>
        {counts.length === 0 && <span>{t(home.offMap.fine, "Nothing needs you")}</span>}
        {counts.map(({ issue, n }) => (
          <span key={issue} className="flex justify-between gap-3">
            <span className={cn(TONE_TEXT[ISSUE_TONE[issue]])}>{ISSUE_NAME[issue](t)}</span>
            <span className="tabular-nums">{n}</span>
          </span>
        ))}
      </TooltipContent>
    </Tooltip>
  );
}

const TONE_TEXT = { error: "text-accent-error", warn: "text-accent-warn", info: "" } as const;

type Name = { kind: "text"; text: string } | { kind: "country"; code: string } | { kind: "none" };

/** The study area holding most of them, else the one GBP's own, else their country's. */
function nameOf(members: readonly Listed[], areas: readonly Area[]): Name {
  let best: { area: Area; n: number } | null = null;
  for (const area of areas) {
    const n = members.filter((l) => km(area.center, l.gmb.location!) * 1000 <= area.radius_m).length;
    if (n > 0 && (best === null || n > best.n)) best = { area, n };
  }
  if (best !== null) return { kind: "text", text: best.area.name };
  if (members.length === 1) return { kind: "text", text: members[0]!.gmb.name };
  const code = members[0]!.gmb.country?.code;
  return code === undefined ? { kind: "none" } : { kind: "country", code };
}

function chipsOf(map: google.maps.Map, located: readonly Listed[]): Chip[] {
  const projection = map.getProjection();
  const centre = map.getCenter();
  const zoom = map.getZoom();
  if (projection === undefined || centre === undefined || zoom === undefined) return []; // before the first render: its bounds_changed tells
  const div = map.getDiv();
  const [hw, hh] = [div.clientWidth / 2, div.clientHeight / 2];
  const scale = 2 ** zoom;
  const c = projection.fromLatLngToPoint(centre)!;
  // px from the centre, the shorter way round the world
  const offset = (at: LatLng) => {
    const p = projection.fromLatLngToPoint(at);
    if (p === null) throw new Error("a point off the map's projection");
    const dx = (((p.x - c.x + 128) % 256) + 256) % 256 - 128;
    return { x: dx * scale, y: (p.y - c.y) * scale };
  };
  const off = located.map((l) => ({ l, v: offset(l.gmb.location!) })).filter(({ v }) => Math.abs(v.x) > hw || Math.abs(v.y) > hh);
  // the inset frame's sides, from the centre
  const side = { right: hw - INSET.right, left: hw - INSET.left, bottom: hh - INSET.bottom, top: hh - INSET.top };
  const reach = (v: { x: number; y: number }) => ({ x: Math.abs(v.x) / (v.x > 0 ? side.right : side.left), y: Math.abs(v.y) / (v.y > 0 ? side.bottom : side.top) });
  const edgeOf = (v: { x: number; y: number }): Edge => {
    const r = reach(v);
    return r.x > r.y ? (v.x > 0 ? "right" : "left") : v.y > 0 ? "bottom" : "top";
  };
  const chip = (members: typeof off, edge: Edge | null): Chip => {
    const v = { x: members.reduce((s, m) => s + m.v.x, 0) / members.length, y: members.reduce((s, m) => s + m.v.y, 0) / members.length };
    const r = reach(v);
    const at = 1 / Math.max(r.x, r.y);
    const e = edge ?? edgeOf(v);
    return {
      key: `${Math.min(...members.map((m) => m.l.gmb.id))}${edge === null ? "" : `:${e}`}`,
      members: members.map((m) => m.l),
      edge: e,
      along: e === "top" || e === "bottom" ? hw + v.x * at : hh + v.y * at,
      deg: (Math.atan2(v.y, v.x) * 180) / Math.PI + 90,
    };
  };
  return groups(off.map(({ l }) => l)).flatMap((ids) => {
    const members = off.filter(({ l }) => ids.has(l.gmb.id));
    const v = { x: members.reduce((s, m) => s + m.v.x, 0) / members.length, y: members.reduce((s, m) => s + m.v.y, 0) / members.length };
    const r = reach(v);
    if (Math.max(r.x, r.y) > 1) return [chip(members, null)];
    // a metro around the view: one chip per edge its GBPs lie past
    return (["top", "right", "bottom", "left"] as const).flatMap((e) => {
      const past = members.filter((m) => edgeOf(m.v) === e);
      return past.length === 0 ? [] : [chip(past, e)];
    });
  });
}

/** Single-linked within LINK_KM, one country each. */
function groups(listed: readonly Listed[]): Set<number>[] {
  const left = new Set(listed);
  const out: Set<number>[] = [];
  for (const seed of listed) {
    if (!left.delete(seed)) continue;
    const group = [seed];
    for (let i = 0; i < group.length; i++) {
      for (const l of left) {
        if (l.gmb.country?.code !== group[i]!.gmb.country?.code || km(l.gmb.location!, group[i]!.gmb.location!) > LINK_KM) continue;
        left.delete(l);
        group.push(l);
      }
    }
    out.push(new Set(group.map((l) => l.gmb.id)));
  }
  return out;
}

function km(a: LatLng, b: LatLng): number {
  const rad = Math.PI / 180;
  const h = Math.sin(((b.lat - a.lat) * rad) / 2) ** 2 + Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin(((b.lng - a.lng) * rad) / 2) ** 2;
  return 12742 * Math.asin(Math.sqrt(h));
}
