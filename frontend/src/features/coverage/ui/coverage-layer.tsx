"use client";

import { cn } from "@evinvest/uikit";
import { useEffect, useRef } from "react";

import { pin } from "@/shared/map";

import { type Code, type Draft, type Member, coverers, toggle } from "../model/coverage";

/** Nobody red and dashed, one worker yellow and dotted, two or more plain: the Figma's three. */
const STROKE = { none: "#e5534b", one: "#e8b931", more: "#d4d4d4", mine: "#2bb3a3" } as const;

/** A code drawn: its outline, its fill, its label; the draft's worker's codes teal while one is edited. */
type Drawn = { code: Code; n: number; mine: "kept" | "added" | "removed" | null; names: string };

/** The study's postal codes over the map, each as its calendar's active workers cover it; a click on one, while an area is edited, takes it in or out. */
export function CoverageLayer({ map, codes, members, draft }: { map: google.maps.Map; codes: readonly Code[]; members: readonly Member[]; draft: Draft | null }) {
  const drawn: Drawn[] = codes.map((code) => {
    const by = coverers(members, code.code, draft ?? undefined);
    const was = draft === null ? null : members.find((m) => m.worker_id === draft.worker);
    const before = was == null ? false : was.coverage === "all" || was.coverage.includes(code.code);
    const after = draft === null ? false : draft.codes === "all" || draft.codes.has(code.code);
    return { code, n: by.length, mine: draft === null ? null : after ? (before ? "kept" : "added") : before ? "removed" : null, names: by.map((m) => m.name).join(", ") };
  });
  const key = JSON.stringify(drawn.map((d) => [d.code.code, d.n, d.mine, d.code.demand]));
  const latest = useRef(drawn);
  useEffect(() => {
    latest.current = drawn;
  });
  const editing = draft !== null;

  useEffect(() => {
    const out: { setMap?: (m: null) => void; remove?: () => void }[] = [];
    for (const d of latest.current) {
      const paths = d.code.rings.map((r) => r.map(([lng, lat]) => ({ lat: lat!, lng: lng! })));
      const stroke = d.mine === "kept" || d.mine === "added" ? STROKE.mine : d.mine === "removed" ? STROKE.none : d.n === 0 ? STROKE.none : d.n === 1 ? STROKE.one : STROKE.more;
      const plain = d.mine === "kept" || (d.mine === null && d.n >= 2);
      const area = new google.maps.Polygon({
        map,
        paths,
        clickable: editing,
        strokeColor: stroke,
        strokeOpacity: plain ? 0.9 : 0,
        strokeWeight: 1.5,
        fillColor: d.mine === "kept" || d.mine === "added" ? STROKE.mine : d.n === 0 ? STROKE.none : "#000000",
        fillOpacity: d.mine === "kept" || d.mine === "added" ? 0.35 : d.n === 0 ? 0.12 : 0,
        zIndex: 2,
      });
      if (editing) area.addListener("click", () => toggle(d.code.code));
      out.push(area);
      if (!plain) {
        // a Polygon draws no dash: its rings again as patterned lines
        const dash = d.mine === "added" || d.n === 0 || d.mine === "removed" ? { path: "M 0,-1 0,1", scale: 2 } : { path: google.maps.SymbolPath.CIRCLE, scale: 1 };
        for (const ring of paths)
          out.push(new google.maps.Polyline({ map, path: ring, clickable: false, strokeOpacity: 0, zIndex: 3, icons: [{ icon: { ...dash, strokeColor: stroke, strokeOpacity: 0.95, fillColor: stroke, fillOpacity: 1 }, offset: "0", repeat: "8px" }] }));
      }
      const label = document.createElement(editing ? "button" : "div");
      label.className = cn("rounded-sm bg-background/85 px-1.5 py-0.5 text-center font-mono text-caption leading-tight shadow", d.n === 0 && d.mine === null ? "text-accent-error" : "text-ink");
      label.style.zIndex = "2";
      label.title = d.names === "" ? `${d.code.code}: nobody` : `${d.code.code}: ${d.names}`;
      const demand = d.code.demand === null ? "" : ` · ${d.code.demand >= 10 ? Math.round(d.code.demand) : d.code.demand.toFixed(1)}`;
      const head = document.createElement("div");
      head.className = "font-medium";
      head.textContent = d.code.code;
      const tail = document.createElement("div");
      tail.className = "text-ink-soft";
      tail.textContent = `${d.n === 0 ? "none" : d.n}${demand}`;
      label.append(head, tail);
      if (editing) label.addEventListener("click", () => toggle(d.code.code));
      out.push(pin(map, label, centre(paths)));
    }
    return () => {
      for (const o of out) {
        o.setMap?.(null);
        o.remove?.();
      }
    };
  }, [map, key, editing]);
  return null;
}

/** The middle of its largest ring's box: where its label stands. */
function centre(paths: google.maps.LatLngLiteral[][]): google.maps.LatLngLiteral {
  const ring = paths.reduce((a, b) => (b.length > a.length ? b : a));
  const lats = ring.map((p) => p.lat);
  const lngs = ring.map((p) => p.lng);
  return { lat: (Math.min(...lats) + Math.max(...lats)) / 2, lng: (Math.min(...lngs) + Math.max(...lngs)) / 2 };
}
