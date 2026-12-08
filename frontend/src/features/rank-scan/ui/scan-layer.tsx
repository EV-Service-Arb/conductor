"use client";

import { cn } from "@evinvest/uikit";
import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";

import { useT } from "@/shared/i18n";
import { corner, pin } from "@/shared/map";

import { type Mark, band, scanKeys, useScanDraw } from "../model/scan";

/** The ranking tab's window, over the map's right. */
const WINDOW_PX = 560;

/** A rival's mark: blue, the colour the map gives what competes with us. */
const RIVAL = "bg-accent-info text-white";

/** Best first: 1–3, 4–10, 11 to the depth, past it. */
export const BAND = ["bg-positive text-white", "bg-accent-warn text-black", "bg-accent-error/60 text-white", "bg-accent-error text-white"] as const;

/** The scan open in a GBP's window, on the shell's map: its points while it is set up (a click leaves one off, the centre dragged), its marks once run. */
export function ScanLayer({ map }: { map: google.maps.Map }) {
  const d = useScanDraw();
  const latest = useRef(d);
  useEffect(() => {
    latest.current = d;
  });
  const key =
    d === null
      ? ""
      : d.kind === "setup"
        ? `s ${d.points.map((p) => `${p.lat},${p.lng}`).join(" ")} ${[...d.off].join(",")}`
        : `r ${d.points.length} ${d.marks.map(markKey).join(",")} ${d.numbers} ${d.selected} ${d.rival} ${d.moved?.join(",") ?? ""} ${d.quadrants.map((q) => q.label).join("|")}`;

  // fitted once per grid, left of the window that reads it
  const grid = d === null ? "" : d.points.map((p) => `${p.lat},${p.lng}`).join(" ");
  useEffect(() => {
    const d = latest.current;
    if (d === null || d.points.length === 0) return;
    const bounds = new google.maps.LatLngBounds();
    for (const p of d.points) bounds.extend(p);
    // the window stands over the map's right edge as far as it reaches into it
    const box = map.getDiv().getBoundingClientRect();
    const covered = Math.max(0, box.right - (window.innerWidth - WINDOW_PX - 16));
    map.fitBounds(bounds, { top: 64, bottom: 64, left: 48, right: covered + 48 });
  }, [map, grid]);

  useEffect(() => {
    const d = latest.current;
    if (d === null) return;
    const drawn: { remove: () => void }[] = [];
    if (d.kind === "setup") {
      d.points.forEach((at, i) => {
        const off = d.off.has(i);
        const dot = document.createElement("button");
        dot.type = "button";
        dot.className = cn("size-3.5 rounded-full border-2 shadow", off ? "border-dashed border-ink-soft bg-transparent" : "border-white bg-primary");
        dot.setAttribute("aria-label", off ? `point ${i + 1}: off` : `point ${i + 1}`);
        dot.style.zIndex = "3";
        dot.addEventListener("click", () => latest.current?.kind === "setup" && latest.current.toggle(i));
        drawn.push(pin(map, dot, at));
      });
      const centre = document.createElement("span");
      centre.className = "block size-6 rounded-full border-4 border-white bg-transparent ring-2 ring-ink shadow-lg";
      centre.style.zIndex = "4";
      drawn.push(pin(map, centre, d.center, { onDrag: (to) => latest.current?.kind === "setup" && latest.current.move(to) }));
    } else {
      d.points.forEach((at, i) => {
        const m = d.marks[i]!;
        if (m === "off") return;
        const dot = document.createElement("button");
        dot.type = "button";
        const selected = d.selected === i;
        if (m === "lacking") {
          dot.className = "size-3 rounded-full border-2 border-dashed border-white/80 bg-black/20";
        } else if (m === "refused") {
          dot.className = "flex size-6 items-center justify-center rounded-full bg-ink-soft text-xs font-semibold text-white shadow";
          dot.textContent = "?";
        } else {
          const b = band(m.rank);
          dot.className = cn(
            "relative flex size-7 items-center justify-center rounded-full text-xs font-semibold tabular-nums shadow-md",
            d.rival ? (m.rank === "Past" ? "bg-ink-soft/60 text-white" : RIVAL) : BAND[b],
            !d.numbers && "size-4",
          );
          if (d.numbers) dot.textContent = m.rank === "Past" ? `${d.depth}+` : String(m.rank.At);
          const rose = d.moved?.[i] ?? null;
          if (rose !== null && rose !== 0) {
            const arrow = document.createElement("span");
            arrow.className = cn("absolute -bottom-3 left-1/2 -translate-x-1/2 rounded bg-background/90 px-0.5 text-xs leading-none", rose > 0 ? "text-positive" : "text-accent-error");
            arrow.textContent = rose > 0 ? `▲${rose}` : `▼${-rose}`;
            dot.append(arrow);
          }
        }
        if (selected) dot.classList.add("ring-2", "ring-white", "ring-offset-2", "ring-offset-ink");
        dot.style.zIndex = selected ? "5" : "3";
        dot.addEventListener("click", () => latest.current?.kind === "read" && latest.current.select(i));
        drawn.push(pin(map, dot, at));
      });
      for (const q of d.quadrants) {
        const chip = document.createElement("span");
        chip.className = "pointer-events-none whitespace-nowrap rounded-md bg-background/90 px-2 py-0.5 text-xs text-ink shadow";
        chip.textContent = q.label;
        chip.style.zIndex = "2";
        drawn.push(pin(map, chip, q.at));
      }
    }
    return () => {
      for (const p of drawn) p.remove();
    };
  }, [map, key]);

  const heat = d?.kind === "read" && d.heat ? d : null;
  const heatKey = heat === null ? "" : `${heat.marks.map(markKey).join(",")} ${grid}`;
  useEffect(() => {
    const d = latest.current;
    if (d === null || d.kind !== "read" || !d.heat) return;
    const overlay = idw(d.points, d.marks, d.depth, d.quadrants.length > 0);
    if (overlay === null) return;
    overlay.setMap(map);
    return () => overlay.setMap(null);
  }, [map, heatKey]);

  return d?.kind === "read" ? <Legend map={map} depth={d.depth} /> : null;
}

const markKey = (m: Mark) => (typeof m === "string" ? m[0] : m.rank === "Past" ? "p" : String(m.rank.At));

/** What the marks' colours say, in the map's corner while a scan is drawn. */
function Legend({ map, depth }: { map: google.maps.Map; depth: number }) {
  const t = useT();
  // the window reading it stands over the map's right
  const box = corner(map, "rank-scan", true);
  const labels = ["1–3", "4–10", `11–${depth}`, `${depth}+`];
  return createPortal(
    <div className="flex items-center gap-2 rounded-md bg-background/90 px-2 py-1 text-xs text-ink shadow" aria-label={t(scanKeys.legend, "Where it ranks")}>
      {labels.map((l, i) => (
        <span key={l} className="flex items-center gap-1">
          <span className={cn("size-3 rounded-full", BAND[i])} />
          {l}
        </span>
      ))}
      <span className="flex items-center gap-1">
        <span className="flex size-4 items-center justify-center rounded-full bg-ink-soft text-xs leading-none text-white">?</span>
        {t(scanKeys.legend.refused, "Google refused")}
      </span>
    </div>,
    box,
  );
}

/** Ranks between the points, each pixel the inverse-distance mean of the marks answered (a miss as depth + 1), banded as the marks are. */
/** The ranks between the points; at 35% under the quadrants' chips, so they read over it. */
function idw(points: readonly { lat: number; lng: number }[], marks: readonly Mark[], depth: number, dim: boolean): google.maps.GroundOverlay | null {
  const known = points.flatMap((p, i) => {
    const m = marks[i]!;
    return typeof m === "string" ? [] : [{ p, r: m.rank === "Past" ? depth + 1 : m.rank.At }];
  });
  if (known.length < 2) return null;
  const lats = points.map((p) => p.lat);
  const lngs = points.map((p) => p.lng);
  const [s, n, w, e] = [Math.min(...lats), Math.max(...lats), Math.min(...lngs), Math.max(...lngs)];
  const size = 96;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (ctx === null) throw new Error("a canvas without a 2d context");
  const img = ctx.createImageData(size, size);
  // the bands' colours, as the marks' legend
  const rgb = [[26, 127, 55], [191, 135, 0], [232, 113, 10], [207, 34, 46]] as const;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const lat = n - ((y + 0.5) / size) * (n - s);
      const lng = w + ((x + 0.5) / size) * (e - w);
      let num = 0;
      let den = 0;
      for (const k of known) {
        const d2 = (k.p.lat - lat) ** 2 + (k.p.lng - lng) ** 2 + 1e-12;
        num += k.r / d2;
        den += 1 / d2;
      }
      const r = num / den;
      const c = rgb[r <= 3 ? 0 : r <= 10 ? 1 : r <= depth ? 2 : 3];
      const o = (y * size + x) * 4;
      img.data[o] = c[0];
      img.data[o + 1] = c[1];
      img.data[o + 2] = c[2];
      img.data[o + 3] = dim ? 89 : 110;
    }
  }
  ctx.putImageData(img, 0, 0);
  return new google.maps.GroundOverlay(canvas.toDataURL(), { north: n, south: s, east: e, west: w }, { clickable: false });
}
