"use client";

import { useResource } from "@evinvest/api/react";
import { Button, Input, Skeleton, ToggleGroup, ToggleGroupItem, toast } from "@evinvest/uikit";
import { Crosshair, Search, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";

import { api } from "@/shared/api";
import type { Area, AreaFrame, AreaMode, LatLng, Locality } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatDistance } from "@/shared/lib/format";
import { distanceM, pin } from "@/shared/map";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

import { citiesLike, cityFrame, frameOf, localityAt } from "../api/areas";
import { isSlug, slugOf } from "../model/areas";
import { areaKeys } from "../model/i18n";
import { SuggestSearch } from "./suggest-search";

const RADII = [1000, 2000, 5000, 10000, 20000];
const MAX_RADIUS_KM = 50;
const FIRST_RADIUS = 5000;
const M_PER_DEG = 111_320;
const EARTH_M = 6_371_008.8;
const RING_POINTS = 120;
const SLUG_MAX = 64;

export type Circle = { center: LatLng; radius_m: number };

/** What is drawn: its mode, the circle (a city's the grid's frame of its people); its city while a point's centre is in the city's circle, a city's own; once named, the area it is saved as (`saved`: an equal one holds that link already). */
export type Drawn = Circle & { mode: AreaMode; city: Locality | null; area: { name: string; slug: string; saved: boolean } | null };

type City = { locality: Locality; secondary: string | null };
type Seed = { mode: AreaMode; center: LatLng; radius_m: number; city: City | null; name: string };

const MODES: readonly AreaMode[] = ["core", "hull", "point"];

const MODE_NAME = {
  core: (t) => t(areaKeys.mode.core, "City · core"),
  hull: (t) => t(areaKeys.mode.hull, "City · hull"),
  point: (t) => t(areaKeys.mode.point, "Point"),
} satisfies Record<AreaMode, (t: ReturnType<typeof useT>) => string>;

const MODE_HINT = {
  core: (t) => t(areaKeys.mode.core.hint, "About the city's centre, holding 80 % of its people; every study of the city shares what it buys"),
  hull: (t) => t(areaKeys.mode.hull.hint, "The smallest circle holding 90 % of its people; every study of the city shares what it buys"),
  point: (t) => t(areaKeys.mode.point.hint, "A circle of your own: nothing else shares what it buys, so its searches cost more"),
} satisfies Record<AreaMode, (t: ReturnType<typeof useT>) => string>;

/** The city's circle: half its viewport tall, to the half km. */
const radiusOf = (l: Locality) => Math.max(500, Math.round(((l.viewport.north - l.viewport.south) * M_PER_DEG) / 2 / 500) * 500);

/** Km as a name carries them, the same in every locale: a name is its link's source. */
const km = (m: number) => `${Number((m / 1000).toFixed(1))} km`;

/** Points around `c` at `r` metres, closed. */
function ring(c: LatLng, r: number): LatLng[] {
  const d = r / EARTH_M;
  const [lat, lng] = [(c.lat * Math.PI) / 180, (c.lng * Math.PI) / 180];
  return Array.from({ length: RING_POINTS + 1 }, (_, i) => {
    const a = (2 * Math.PI * i) / RING_POINTS;
    const lat2 = Math.asin(Math.sin(lat) * Math.cos(d) + Math.cos(lat) * Math.sin(d) * Math.cos(a));
    const lng2 = lng + Math.atan2(Math.sin(a) * Math.sin(d) * Math.cos(lat), Math.cos(d) - Math.sin(lat) * Math.sin(lat2));
    return { lat: (lat2 * 180) / Math.PI, lng: (lng2 * 180) / Math.PI };
  });
}

/** The first of `base`, `base-2`, … no area holds, or one `same` as what is drawn; an area is never drawn over from here. */
function linkOf(base: string, same: (held: Area) => boolean, areas: readonly Area[]): { slug: string; saved: boolean } {
  for (let n = 1; ; n++) {
    const slug = n === 1 ? base : `${base.slice(0, SLUG_MAX - String(n).length - 1)}-${n}`;
    const held = areas.find((a) => a.slug === slug);
    if (held === undefined) return { slug, saved: false };
    if (same(held)) return { slug, saved: true };
  }
}

/**
 * An area drawn on `map`: a city searched for or clicked in, its circle the grid's frame of its people (`core` about its centre, `hull` about any), shown before it is saved;
 * or a point's circle, around a city or a point clicked, its centre dragged anywhere, its radius picked, named `<city> × <radius>` while the centre is in the city's circle, else by hand. `children` get what is drawn, and `reread` for after it is saved.
 */
export function AreaDraw({ map, left, initial, children }: { map: google.maps.Map; left: number; initial: Area | null; children: (drawn: Drawn | null, reread: () => void) => ReactNode }) {
  const areas = useResource(api, "/areas");
  if (areas.status === "loading") return <Skeleton className="m-4 h-9" />;
  if (areas.status === "error")
    return (
      <div className="p-4">
        <ErrorState failure={areas.failure} onRetry={areas.reload} />
      </div>
    );
  const draw = (seed: Seed | null) => <Drawing map={map} left={left} seed={seed} areas={areas.data.areas} reread={areas.reload} render={children} />;
  if (initial === null) return draw(null);
  if (initial.city === null) return draw({ mode: initial.mode, center: initial.center, radius_m: initial.radius_m, city: null, name: initial.name });
  return <SeededCity placeId={initial.city} initial={initial} draw={draw} />;
}

/** An area drawn from a city: the city read first, for its circle. */
function SeededCity({ placeId, initial, draw }: { placeId: string; initial: Area; draw: (seed: Seed) => ReactNode }) {
  const city = useResource(api, "/kit/cities/{place_id}", { params: { path: { place_id: placeId } } });
  if (city.status === "loading") return <Skeleton className="m-4 h-9" />;
  if (city.status === "error")
    return (
      <div className="p-4">
        <ErrorState failure={city.failure} onRetry={city.reload} />
      </div>
    );
  return draw({ mode: initial.mode, center: initial.center, radius_m: initial.radius_m, city: { locality: city.data, secondary: city.data.country }, name: "" });
}

function Drawing({ map, left, seed, areas, reread, render }: { map: google.maps.Map; left: number; seed: Seed | null; areas: readonly Area[]; reread: () => void; render: (drawn: Drawn | null, reread: () => void) => ReactNode }) {
  const t = useT();
  const locale = useLocale();
  const size = useControlSize();
  const button = useButtonSize();
  const [mode, setMode] = useState<AreaMode>(seed?.mode ?? "core");
  const [center, setCenter] = useState<LatLng | null>(seed?.center ?? null);
  const [city, setCity] = useState<City | null>(seed?.city ?? null);
  const [radius, setRadius] = useState(seed?.radius_m ?? FIRST_RADIUS);
  const [custom, setCustom] = useState(!RADII.includes(radius));
  const [named, setNamed] = useState(seed?.name ?? "");
  // bumped as a base is picked: the map is fitted to the circle again, not while its centre is dragged
  const [framed, setFramed] = useState(0);

  const pickCity = useCallback((locality: Locality, secondary: string | null) => {
    const r = radiusOf(locality);
    setCity({ locality, secondary });
    setCenter(locality.location);
    setRadius(r);
    setCustom(!RADII.includes(r));
    setFramed((f) => f + 1);
  }, []);

  useEffect(() => {
    const click = map.addListener("click", (e: google.maps.MapMouseEvent) => {
      if (e.latLng === null) return; // a click Google gives no point (off the world)
      const at = e.latLng.toJSON();
      localityAt(at).then(
        (locality) => {
          if (locality !== null) return pickCity(locality, locality.country);
          if (mode !== "point") return void toast(t(areaKeys.noCity, "No city here: a city's area is drawn from one"));
          setCity(null);
          setCenter(at);
          setFramed((f) => f + 1);
        },
        (err: unknown) => notifyFailure(err, t),
      );
    });
    map.setOptions({ draggableCursor: "crosshair" });
    return () => {
      click.remove();
      map.setOptions({ draggableCursor: null });
    };
  }, [map, pickCity, mode, t]);

  const point = mode === "point";
  const cityName = city === null ? "" : `${city.locality.name} · ${mode}`;
  const citySlug = slugOf(cityName).slice(0, SLUG_MAX);
  const cityLink = point || city === null || !isSlug(citySlug) ? null : linkOf(citySlug, (held) => held.mode === mode && held.city === city.locality.place_id, areas);
  // the grid's frame of the city, read for the slug it is saved as: one study, previewed and saved
  const [frame, setFrame] = useState<(AreaFrame & { of: string }) | null>(null);
  const frameKey = cityLink === null || city === null ? null : `${cityLink.slug}|${city.locality.place_id}|${mode}`;
  useEffect(() => {
    if (frameKey === null || cityLink === null || city === null || mode === "point") return;
    let live = true;
    cityFrame(cityLink.slug, city.locality.place_id, mode).then(
      (f) => {
        if (!live) return;
        setFrame({ ...f, of: frameKey });
        setFramed((n) => n + 1);
      },
      (e: unknown) => live && notifyFailure(e, t),
    );
    return () => {
      live = false;
    };
    // `frameKey` is the slug, the city and the mode, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [frameKey, t]);
  const framedCity = !point && frame !== null && frame.of === frameKey ? frame : null;
  const shown: Circle | null = point ? (center === null ? null : { center, radius_m: radius }) : framedCity;

  const placed = shown !== null;
  const circle = useRef<google.maps.Circle | null>(null);
  useEffect(() => {
    if (!placed) return;
    const drawn = new google.maps.Circle({ map, strokeColor: "#ffffff", strokeWeight: 2, fillColor: "#ffffff", fillOpacity: 0.08, clickable: false });
    circle.current = drawn;
    return () => {
      circle.current = null;
      drawn.setMap(null);
    };
  }, [map, placed]);
  useEffect(() => {
    if (shown !== null) circle.current?.setOptions({ center: shown.center, radius: shown.radius_m });
  }, [shown?.center.lat, shown?.center.lng, shown?.radius_m]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const drawn = circle.current;
    if (drawn === null) return;
    const bounds = drawn.getBounds();
    if (bounds === null) throw new Error("a circle on the map has no bounds");
    map.fitBounds(bounds, { top: 48, right: 48, bottom: 48, left: left + 48 });
  }, [map, placed, framed, shown?.radius_m, left]);

  const centre = useRef<ReturnType<typeof pin> | null>(null);
  const pinned = point && center !== null;
  useEffect(() => {
    if (!pinned || center === null) return;
    const dot = document.createElement("div");
    dot.className = "block size-8 rounded-full border-4 border-white bg-primary shadow-lg ring-2 ring-ink active:cursor-grabbing";
    dot.style.zIndex = "3";
    dot.setAttribute("aria-label", t(areaKeys.centre, "The area's centre: drag it"));
    const p = pin(map, dot, center, { onMoving: setCenter, onDrag: setCenter });
    centre.current = p;
    return () => {
      centre.current = null;
      p.remove();
    };
    // the pin follows `center` through `move`: it is rebuilt only when it comes or goes
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, pinned, t]);
  useEffect(() => {
    if (center !== null) centre.current?.move(center);
  }, [center]);

  const inCity = point && city !== null && center !== null && distanceM(center, city.locality.location) <= radiusOf(city.locality);
  useEffect(() => {
    if (!inCity) return;
    const edge = new google.maps.Polyline({
      map,
      path: ring(city.locality.location, radiusOf(city.locality)),
      clickable: false,
      strokeOpacity: 0,
      icons: [{ icon: { path: "M 0,-1 0,1", strokeColor: "#ffffff", strokeOpacity: 0.7, scale: 2 }, offset: "0", repeat: "12px" }],
    });
    return () => edge.setMap(null);
    // `city` is its place, by value
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, inCity, city?.locality.place_id]);

  const name = point ? (inCity ? `${city.locality.name} × ${km(radius)}` : named.trim()) : cityName;
  const base = slugOf(name).slice(0, SLUG_MAX);
  const samePoint = (held: Area) => held.mode === "point" && center !== null && held.center.lat === center.lat && held.center.lng === center.lng && held.radius_m === radius;
  const drawn: Drawn | null = point
    ? center === null
      ? null
      : { mode, center, radius_m: radius, city: inCity ? city.locality : null, area: name === "" || !isSlug(base) ? null : { name, ...linkOf(base, samePoint, areas) } }
    : framedCity === null || city === null || cityLink === null
      ? null
      : { mode, center: framedCity.center, radius_m: framedCity.radius_m, city: city.locality, area: { name, ...cityLink } };

  return (
    <>
      <div className="flex flex-col gap-3 p-4">
        <ToggleGroup type="single" variant="outline" size="sm" value={mode} onValueChange={(v) => v !== "" && setMode(v as AreaMode)} aria-label={t(areaKeys.mode, "What a study of it stands on")}>
          {MODES.map((m) => (
            <ToggleGroupItem key={m} value={m} title={MODE_HINT[m](t)}>
              {MODE_NAME[m](t)}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        {city !== null ? (
          <div className="flex h-9 items-center gap-2 rounded-md border border-border px-3 text-sm">
            <Search aria-hidden className="size-4 shrink-0 text-ink-soft" />
            <span className="truncate text-ink">{city.locality.name}</span>
            {city.secondary !== null && <span className="min-w-0 flex-1 truncate text-ink-soft">{city.secondary}</span>}
            <Button variant="ghost" size={button("xs")} icon className="ml-auto" aria-label={t(areaKeys.clear, "Pick another")} onClick={() => (setCity(null), setCenter(null))}>
              <X aria-hidden />
            </Button>
          </div>
        ) : (
          <SuggestSearch
            placeholder={t(areaKeys.search, "City or town")}
            none={t(areaKeys.noneFound, "No city found.")}
            ask={citiesLike}
            onPick={(s) =>
              void frameOf(s.place_id).then(
                (locality) => pickCity(locality, s.secondary),
                (e: unknown) => notifyFailure(e, t),
              )
            }
          />
        )}
        {!point ? (
          city === null ? (
            <p className="flex items-center gap-2 text-xs text-ink-soft">
              <Crosshair aria-hidden className="size-3.5" />
              {t(areaKeys.orClickCity, "or click the map in a city")}
            </p>
          ) : (
            <p className="text-xs text-ink-soft">{framedCity === null ? t(areaKeys.framing, "Framing the city by its people…") : t(areaKeys.framed, "Its people's circle: {radius}", { radius: formatDistance(framedCity.radius_m, locale) })}</p>
          )
        ) : center === null ? (
          <p className="flex items-center gap-2 text-xs text-ink-soft">
            <Crosshair aria-hidden className="size-3.5" />
            {t(areaKeys.orClick, "or click the map: its city, else a circle around the point")}
          </p>
        ) : (
          !inCity && (
            <p className="flex items-center gap-2 text-xs text-ink-soft">
              <Crosshair aria-hidden className="size-3.5 shrink-0" />
              <span className="flex-1">{city === null ? t(areaKeys.aroundPoint, "A circle around the point") : t(areaKeys.leftCity, "The centre is out of {city}: name the area", { city: city.locality.name })}</span>
              <span className="font-mono tabular-nums">
                {center.lat.toFixed(4)}, {center.lng.toFixed(4)}
              </span>
              {city === null && (
                <Button variant="ghost" size={button("xs")} icon aria-label={t(areaKeys.clear, "Pick another")} onClick={() => setCenter(null)}>
                  <X aria-hidden />
                </Button>
              )}
            </p>
          )
        )}
        {point && center !== null && (
          <div className="flex flex-wrap items-center gap-2 text-xs text-ink-soft">
            <span>{t(areaKeys.radius, "radius")}</span>
            <ToggleGroup type="single" variant="outline" size="sm" value={custom ? "" : String(radius)} onValueChange={(v) => v !== "" && (setRadius(Number(v)), setCustom(false))}>
              {RADII.map((r) => (
                <ToggleGroupItem key={r} value={String(r)} className="tabular-nums">
                  {formatDistance(r, locale)}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            {custom ? (
              <Input size={size} type="number" min={0.1} max={MAX_RADIUS_KM} step={0.1} value={radius / 1000} onChange={(e) => Number(e.target.value) > 0 && Number(e.target.value) <= MAX_RADIUS_KM && setRadius(Math.round(Number(e.target.value) * 1000))} aria-label={t(areaKeys.radiusKm, "Radius, km")} className="w-20 tabular-nums" />
            ) : (
              <Button variant="outline" size={button("sm")} aria-label={t(areaKeys.otherRadius, "Another radius")} onClick={() => setCustom(true)}>
                …
              </Button>
            )}
          </div>
        )}
        {point && center !== null && !inCity && <Input size={size} value={named} onChange={(e) => setNamed(e.target.value)} placeholder={t(areaKeys.namePlaceholder, "Chassieu")} aria-label={t(areaKeys.name, "Its name")} aria-invalid={named.trim() === "" || !isSlug(base)} />}
        {name !== "" && !isSlug(base) && <p className="text-xs text-accent-error">{t(areaKeys.badName, "A name needs a Latin letter or a digit: its link is made of them.")}</p>}
      </div>
      {render(drawn, reread)}
    </>
  );
}
