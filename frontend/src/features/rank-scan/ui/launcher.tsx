"use client";

import { Button, Checkbox, Input, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { Plus } from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import { LANG, type Listed } from "@/entities/gmb";
import { usd } from "@/entities/tokens";
import type { LatLng, RankScanQuote } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

import { M_PER_MI, type Setup, VIA_NAME, type Via, drawScan, milesIn, pointsOf, quoteScan, scanKeys, startScan, useScanSources } from "../model/scan";

const SIDES = [3, 5, 7, 9, 11, 13, 15] as const;
const RINGS = [1, 2, 3, 4, 5, 6, 7] as const;
const DEPTHS = [20, 40, 60, 80, 100] as const;
const ZOOMS = [13, 15, 17] as const;

type Source = { kind: "listing"; via: Via | null } | { kind: "maps_pack"; zoom: number | null; device: "mobile" | "desktop" | null };

type Shape = { kind: "square"; side: number } | { kind: "rings"; rings: number };

/**
 * A scan of `listed` set up: its terms (its category's first, free text besides), a square or rings about its pin
 * (dragged elsewhere on the map, points left off by a click), the spacing in its country's unit, how deep an
 * ordering is read, and where the orderings come from (a listing of the Via picked, or the Maps pack where this conductor has a
 * source for it);
 * what it asks and costs said before it is run. Opens on `last`, the GBP's last scan's setup;
 * a GBP never scanned opens with nothing picked.
 */
export function Launcher({ listed: { gmb }, offered, last, onStarted }: { listed: Listed; offered: readonly string[]; last: Setup | null; onStarted: (scan: number) => void }) {
  const t = useT();
  const size = useControlSize();
  const button = useButtonSize();
  const miles = milesIn(gmb.country?.code);
  const unit = miles ? M_PER_MI : 1000;
  const pinAt = gmb.location === null ? null : { lat: gmb.location.lat, lng: gmb.location.lng };
  const [terms, setTerms] = useState<string[]>(last?.terms ?? []);
  const [typed, setTyped] = useState("");
  const [shape, setShape] = useState<Shape | null>(last === null ? null : last.shape.kind === "square" ? { kind: "square", side: last.shape.side } : { kind: "rings", rings: last.shape.rings });
  const [spacing, setSpacing] = useState(last === null ? "" : String(Math.round((last.spacing_m / unit) * 100) / 100));
  const [depth, setDepth] = useState<number | null>(last?.depth ?? null);
  const sources = useScanSources();
  const why = sources.status === "ok" ? sources.data : null;
  const lone = why !== null && why.vias.length === 1 ? why.vias[0]! : null;
  const [source, setSource] = useState<Source | null>(last === null ? null : last.source.kind === "listing" ? { kind: "listing", via: null } : { kind: "maps_pack", zoom: last.source.zoom, device: last.source.device });
  const via = source?.kind === "listing" ? (source.via ?? lone) : null;
  const language = gmb.country === null ? null : LANG[gmb.country.code];
  const [center, setCenter] = useState<LatLng | null>(last?.center ?? pinAt);
  const [off, setOff] = useState<ReadonlySet<number>>(new Set(last?.off ?? []));
  const [quoted, setQuoted] = useState<{ of: string; quote: RankScanQuote } | null>(null);
  const [starting, setStarting] = useState(false);

  const spacingM = Math.round(Number(spacing) * unit);
  const setup: Setup | null = useMemo(() => {
    if (gmb.place_id === null || pinAt === null || center === null || shape === null || depth === null || terms.length === 0 || !(spacingM > 0) || source === null || language === null) return null;
    if (source.kind === "maps_pack" && (source.zoom === null || source.device === null)) return null;
    if (source.kind === "listing" && via === null) return null;
    return {
      target: { place_id: gmb.place_id, name: gmb.name, at: pinAt },
      terms,
      language,
      shape: shape.kind === "square" ? { kind: "square", side: shape.side } : { kind: "rings", rings: shape.rings },
      spacing_m: spacingM,
      center,
      off: [...off].sort((a, b) => a - b),
      depth,
      source: source.kind === "listing" ? { kind: "listing" } : { kind: "maps_pack", zoom: source.zoom!, device: source.device! },
    };
    // the pin and the place are the GBP's, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gmb.place_id, gmb.name, pinAt?.lat, pinAt?.lng, center, shape, depth, terms, spacingM, off, source, language, via]);
  const key = JSON.stringify([setup, via]);
  const [refused, setRefused] = useState<string | null>(null);
  const [count, setCount] = useState(0);

  useEffect(() => {
    if (setup === null) return drawScan(null);
    let live = true;
    pointsOf(setup).then(
      ({ points }) => {
        if (!live) return;
        setRefused(null);
        setCount(points.length - setup.off.length);
        drawScan({
          kind: "setup",
          points,
          off,
          center: setup.center,
          toggle: (i) => setOff((o) => (o.has(i) ? new Set([...o].filter((x) => x !== i)) : new Set([...o, i]))),
          move: setCenter,
        });
      },
      (e: unknown) => live && (setRefused(e instanceof Error ? e.message : String(e)), drawScan(null)),
    );
    quoteScan(setup, via).then(
      (q) => live && setQuoted({ of: key, quote: q }),
      (e: unknown) => live && notifyFailure(e, t),
    );
    return () => {
      live = false;
    };
    // `key` is the setup, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  useEffect(() => () => drawScan(null), []);

  if (gmb.state === "draft" || gmb.state === "verifying") return <p className="text-sm text-ink-soft">{t(scanKeys.notOnGoogle, "Not in the pack until Google verifies it: nothing to scan yet.")}</p>;
  if (gmb.place_id === null || pinAt === null) return <p className="text-sm text-ink-soft">{t(scanKeys.noPin, "It has no point on the map: place it first.")}</p>;

  const all = [...new Set([...offered, ...terms])];
  const toggle = (term: string) => setTerms((ts) => (ts.includes(term) ? ts.filter((x) => x !== term) : [...ts, term]));
  const add = () => {
    const term = typed.trim();
    if (term !== "" && !terms.includes(term)) setTerms([...terms, term]);
    setTyped("");
  };
  const quote = quoted !== null && quoted.of === key ? quoted.quote : null;
  const searches = quote === null ? null : quote.searches.first;
  const cost = quote === null ? null : quote.searches.first * quote.search;
  const most = quote === null ? null : quote.searches.at_most * quote.search;
  const grid = shape === null ? "" : shape.kind === "square" ? `${shape.side}×${shape.side}` : t(scanKeys.rings.n, "{n} rings", { n: shape.rings });
  const fits = quote !== null && cost !== null && cost > quote.balance && shape?.kind === "square" && quote.search > 0
    ? SIDES.filter((s) => s * s * terms.length * quote.search <= quote.balance).at(-1)
    : undefined;
  const action =
    setup === null
      ? null
      : terms.length === 1
        ? t(scanKeys.action.one, "Scan ‘{term}’ · {grid} · {points} pts · {cost}", { term: terms[0]!, grid, points: count, cost: cost === null ? "…" : usd(cost) })
        : source?.kind === "maps_pack"
          ? t(scanKeys.action.serps, "Scan {n} terms · {grid} · {searches} Maps packs · {cost}", { n: terms.length, grid, searches: searches ?? "…", cost: cost === null ? "…" : usd(cost) })
          : t(scanKeys.action.many, "Scan {n} terms · {grid} · {searches} listings · {cost}", { n: terms.length, grid, searches: searches ?? "…", cost: cost === null ? "…" : usd(cost) });

  return (
    <div className="flex flex-col gap-4">
      {gmb.state === "suspended" && <p className="rounded-md bg-accent-warn/15 px-3 py-2 text-sm text-ink">{t(scanKeys.suspended, "Suspended: Google may show it nowhere, and the scan would say so.")}</p>}
      <section className="flex flex-col gap-2">
        <h4 className="text-xs font-medium text-ink-soft">{t(scanKeys.terms, "Terms")}</h4>
        {all.length === 0 && <p className="text-sm text-ink-soft">{t(scanKeys.terms.none, "Its category tracks no keywords: type one.")}</p>}
        <ul className="flex flex-wrap gap-2">
          {all.map((term) => (
            <li key={term}>
              <label className={cn("flex items-center gap-2 rounded-md border border-border px-2 py-1 text-sm", terms.includes(term) && "border-primary")}>
                <Checkbox checked={terms.includes(term)} onCheckedChange={() => toggle(term)} />
                {term}
                {!offered.includes(term) && <span className="text-xs text-ink-soft">{t(scanKeys.terms.own, "typed")}</span>}
              </label>
            </li>
          ))}
        </ul>
        <div className="flex gap-2">
          <Input size={size} value={typed} onChange={(e) => setTyped(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add()} placeholder={t(scanKeys.terms.typed, "Another term")} aria-label={t(scanKeys.terms.typed, "Another term")} />
          <Button variant="outline" size={button("sm")} onClick={add} disabled={typed.trim() === ""}>
            <Plus aria-hidden />
            {t(scanKeys.terms.add, "Add")}
          </Button>
        </div>
      </section>
      <section className="flex flex-col gap-2">
        <h4 className="text-xs font-medium text-ink-soft">{t(scanKeys.source, "Where the orderings come from")}</h4>
        <ToggleGroup type="single" variant="outline" size="sm" value={source?.kind ?? ""} onValueChange={(v) => v === "listing" ? setSource({ kind: "listing", via: null }) : v === "maps_pack" && setSource({ kind: "maps_pack", zoom: null, device: null })} aria-label={t(scanKeys.source, "Where the orderings come from")}>
          <ToggleGroupItem value="listing" disabled={why === null || why.vias.length === 0}>
            {t(scanKeys.source.listingName, "Listing")}
          </ToggleGroupItem>
          <ToggleGroupItem value="maps_pack" disabled={why === null || why.maps_pack !== null} title={why?.maps_pack ?? undefined}>
            {t(scanKeys.source.mapsName, "Maps pack")}
          </ToggleGroupItem>
        </ToggleGroup>
        {why?.maps_pack != null && <p className="text-xs text-ink-soft">{t(scanKeys.source.mapsUnavailable, "Maps pack unavailable: {why}", { why: why.maps_pack })}</p>}
        {language === null && <p className="text-xs text-ink-soft">{t(scanKeys.source.noCountry, "It has no country, so the language its terms are asked in is unknown.")}</p>}
        {source?.kind === "listing" && why !== null && (
          <div className="flex flex-wrap items-center gap-2 text-sm text-ink">
            {t(scanKeys.source.via, "Answered by")}
            <ToggleGroup type="single" variant="outline" size="sm" value={via ?? ""} onValueChange={(v) => (v === "places" || v === "data_for_seo") && setSource({ kind: "listing", via: v })}>
              {why.vias.map((v) => (
                <ToggleGroupItem key={v} value={v}>
                  {VIA_NAME[v]}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
          </div>
        )}
        {source?.kind === "maps_pack" && (
          <div className="flex flex-wrap items-center gap-2 text-sm text-ink">
            {t(scanKeys.source.zoom, "Zoom")}
            <ToggleGroup type="single" variant="outline" size="sm" value={source.zoom === null ? "" : String(source.zoom)} onValueChange={(v) => v !== "" && setSource({ ...source, zoom: Number(v) })}>
              {ZOOMS.map((z) => (
                <ToggleGroupItem key={z} value={String(z)} className="tabular-nums">
                  {z}z
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            <ToggleGroup type="single" variant="outline" size="sm" value={source.device ?? ""} onValueChange={(v) => (v === "mobile" || v === "desktop") && setSource({ ...source, device: v })}>
              <ToggleGroupItem value="mobile">{t(scanKeys.source.mobile, "Phone")}</ToggleGroupItem>
              <ToggleGroupItem value="desktop">{t(scanKeys.source.desktop, "Desktop")}</ToggleGroupItem>
            </ToggleGroup>
          </div>
        )}
      </section>
      <section className="flex flex-col gap-2">
        <h4 className="text-xs font-medium text-ink-soft">{t(scanKeys.grid, "Grid")}</h4>
        <ToggleGroup type="single" variant="outline" size="sm" value={shape?.kind === "square" ? String(shape.side) : ""} onValueChange={(v) => v !== "" && (setShape({ kind: "square", side: Number(v) }), setOff(new Set()))} aria-label={t(scanKeys.square, "A square of points")}>
          {SIDES.map((s) => (
            <ToggleGroupItem key={s} value={String(s)} className="tabular-nums">
              {s}×{s}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <ToggleGroup type="single" variant="outline" size="sm" value={shape?.kind === "rings" ? String(shape.rings) : ""} onValueChange={(v) => v !== "" && (setShape({ kind: "rings", rings: Number(v) }), setOff(new Set()))} aria-label={t(scanKeys.rings, "Rings about the centre")}>
          {RINGS.map((r) => (
            <ToggleGroupItem key={r} value={String(r)} className="tabular-nums" title={t(scanKeys.rings.n, "{n} rings", { n: r })}>
              ◎{r}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <label className="flex items-center gap-2 text-sm text-ink">
          {t(scanKeys.spacing, "Between points")}
          <Input size={size} type="number" min={0.1} step={0.1} value={spacing} onChange={(e) => setSpacing(e.target.value)} className="w-24 tabular-nums" />
          {miles ? "mi" : "km"}
        </label>
        <div className="flex items-center gap-2 text-sm text-ink">
          {t(scanKeys.depth, "Read to")}
          <ToggleGroup type="single" variant="outline" size="sm" value={depth === null ? "" : String(depth)} onValueChange={(v) => v !== "" && setDepth(Number(v))}>
            {DEPTHS.map((d) => (
              <ToggleGroupItem key={d} value={String(d)}>
                {d}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </div>
        <p className="text-xs text-ink-soft">
          {center !== null && pinAt !== null && (center.lat !== pinAt.lat || center.lng !== pinAt.lng) ? (
            <button type="button" className="underline" onClick={() => setCenter(pinAt)}>
              {t(scanKeys.center.back, "Centred off its pin: back on it")}
            </button>
          ) : (
            t(scanKeys.center, "Centred on its pin: drag the centre on the map; a click on a point leaves it off.")
          )}
          {off.size > 0 && ` ${t(scanKeys.off, "{n} off, neither asked nor charged", { n: off.size })}`}
        </p>
        {refused !== null && <p className="text-sm text-accent-error">{refused}</p>}
      </section>
      {action !== null && quote !== null && (
        <div className="flex flex-col gap-1">
          <Button
            size={button("md")}
            disabled={starting || (cost !== null && cost > quote.balance)}
            onClick={() => {
              setStarting(true);
              startScan(gmb.id, setup!, via).then(
                (s) => (drawScan(null), onStarted(s.id)),
                (e: unknown) => (setStarting(false), notifyFailure(e, t)),
              );
            }}
          >
            {action}
          </Button>
          <p className="text-xs text-ink-soft">
            {most !== null && most !== cost && t(scanKeys.cost.most, "At most {n}. ", { n: usd(most) })}
            {quote.rival === null
              ? t(scanKeys.cost.serp, "One Maps pack per point and term; it describes every place in it.")
              : t(scanKeys.cost.rival, "Each rival no listing described: {n}, once. Your gmails' own Maps keys cost nothing.", { n: usd(quote.rival) })}
            {cost !== null && cost > quote.balance && (fits === undefined ? ` ${t(scanKeys.cost.none, "You can spend {n}: no grid of these terms fits.", { n: usd(quote.balance) })}` : ` ${t(scanKeys.cost.fits, "{side}×{side} fits your {n}.", { side: fits, n: usd(quote.balance) })}`)}
          </p>
          <p className="text-xs text-ink-soft">
            {source?.kind === "maps_pack"
              ? t(scanKeys.source.maps, "The Maps pack as Maps shows it from each point, ads left out.")
              : t(scanKeys.source.listing, "{via}'s listing from each point: it follows the Maps pack, and is not it.", { via: via === null ? "…" : VIA_NAME[via] })}
          </p>
        </div>
      )}
    </div>
  );
}
