"use client";

import { cn } from "@evinvest/uikit";
import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";

import { useT } from "@/shared/i18n";
import { corner, pin } from "@/shared/map";

import { type Mark, band, scanKeys, useScanDraw } from "../model/scan";

/** The ranking tab's window, over the map's right. */
const WINDOW_PX = 560;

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
        : `r ${d.points.length} ${d.marks.map(markKey).join(",")} ${d.numbers} ${d.selected}`;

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
          dot.className = cn("flex size-7 items-center justify-center rounded-full text-xs font-semibold tabular-nums shadow-md", BAND[b], !d.numbers && "size-4");
          if (d.numbers) dot.textContent = m.rank === "Past" ? `${d.depth}+` : String(m.rank.At);
        }
        if (selected) dot.classList.add("ring-2", "ring-white", "ring-offset-2", "ring-offset-ink");
        dot.style.zIndex = selected ? "5" : "3";
        dot.addEventListener("click", () => latest.current?.kind === "read" && latest.current.select(i));
        drawn.push(pin(map, dot, at));
      });
    }
    return () => {
      for (const p of drawn) p.remove();
    };
  }, [map, key]);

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
