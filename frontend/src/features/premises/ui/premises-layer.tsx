"use client";

import { Button, Card, CardContent, CardHeader, CloseButton, Input, Textarea, useDismissableLayer } from "@evinvest/uikit";
import { Copy, Trash2 } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { windowKeys } from "@/entities/gmb";
import { premisesKeys, usePremises } from "@/entities/premises";
import { api, ok } from "@/shared/api";
import type { Premises } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { pin } from "@/shared/map";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

/** The caller's premises on the map, each a dark square dragged to where it stands; a click opens its card. */
export function PremisesLayer({ map }: { map: google.maps.Map }) {
  const t = useT();
  const premises = usePremises();
  const [open, setOpen] = useState<number | null>(null);
  const listed = premises.status === "ok" ? premises.data.premises : [];
  const drawnKey = listed.map((p) => `${p.id}:${p.at.lat},${p.at.lng}:${p.name}`).join(" ");
  const latest = useRef({ listed, reload: premises.reload, t });
  useEffect(() => {
    latest.current = { listed, reload: premises.reload, t };
  });

  useEffect(() => {
    const { listed, reload, t } = latest.current;
    const drawn = listed.map((p) => {
      const dot = document.createElement("span");
      dot.title = p.name;
      dot.className = "flex size-6 items-center justify-center rounded-md border-2 border-background bg-ink shadow-md";
      dot.style.zIndex = "1";
      dot.append(house());
      dot.addEventListener("click", () => setOpen(p.id));
      return pin(map, dot, p.at, {
        onDrag: (at) =>
          void ok(api.PUT("/premises/{id}", { params: { path: { id: p.id } }, body: { name: p.name, at, note: p.note } }))
            .then(reload)
            .catch((e: unknown) => notifyFailure(e, t)),
      });
    });
    return () => {
      for (const d of drawn) d.remove();
    };
  }, [map, drawnKey]);

  const shown = listed.find((p) => p.id === open);
  return shown === undefined ? null : <OnPoint map={map} at={shown.at}><PremisesCard key={shown.id} premises={shown} onClose={() => setOpen(null)} onChanged={premises.reload} /></OnPoint>;
}

/** Saved as it is left; deleted at once. */
function PremisesCard({ premises: p, onClose, onChanged }: { premises: Premises; onClose: () => void; onChanged: () => void }) {
  const t = useT();
  const size = useControlSize();
  const button = useButtonSize();
  const [name, setName] = useState(p.name);
  const [note, setNote] = useState(p.note ?? "");
  const [copied, setCopied] = useState(false);
  useDismissableLayer({ enabled: true, onDismiss: onClose, pointerOutside: false });
  const save = async () => {
    const said = { name: name.trim(), note: note.trim() === "" ? null : note.trim() };
    if (said.name === "" || (said.name === p.name && said.note === p.note)) return;
    try {
      await ok(api.PUT("/premises/{id}", { params: { path: { id: p.id } }, body: { ...said, at: p.at } }));
      onChanged();
    } catch (e) {
      notifyFailure(e, t);
    }
  };
  const remove = async () => {
    try {
      await ok(api.DELETE("/premises/{id}", { params: { path: { id: p.id } } }));
      onClose();
      onChanged();
    } catch (e) {
      notifyFailure(e, t);
    }
  };
  const copy = async () => {
    await navigator.clipboard.writeText(`https://www.google.com/maps/search/?api=1&query=${p.at.lat},${p.at.lng}`);
    setCopied(true);
  };
  return (
    <Card role="dialog" aria-label={p.name} className="pointer-events-auto w-80 gap-3 py-4 shadow-overlay">
      <CardHeader className="flex items-center gap-2 px-4">
        <span className="min-w-0 flex-1 text-xs font-semibold tracking-wide text-ink-soft uppercase">{t(premisesKeys.card, "Premises")}</span>
        <CloseButton size={button("sm")} label={t(windowKeys.close, "Close the window")} onClose={onClose} />
      </CardHeader>
      <CardContent className="flex flex-col gap-2 px-4">
        <Input
          size={size}
          value={name}
          aria-label={t(premisesKeys.name, "Name")}
          onChange={(e) => setName(e.target.value)}
          onBlur={() => void save()}
          onKeyDown={(e) => e.key === "Enter" && void save()}
        />
        <Textarea size={size} rows={2} value={note} placeholder={t(premisesKeys.note, "A note: what it is good for")} aria-label={t(premisesKeys.note, "A note: what it is good for")} onChange={(e) => setNote(e.target.value)} onBlur={() => void save()} />
        <span className="font-mono text-xs text-ink-faint tabular-nums">
          {p.at.lat.toFixed(5)}, {p.at.lng.toFixed(5)} · {t(premisesKeys.drag, "drag its square to move it")}
        </span>
        <div className="flex items-center gap-2">
          <Button variant="outline" size={button("sm")} onClick={() => void copy()}>
            <Copy aria-hidden />
            {copied ? t(premisesKeys.copied, "Copied") : t(premisesKeys.copy, "Maps link")}
          </Button>
          <span className="flex-1" />
          <Button variant="ghost" size={button("sm")} onClick={() => void remove()}>
            <Trash2 aria-hidden />
            {t(premisesKeys.delete, "Delete")}
          </Button>
        </div>
      </CardContent>
    </Card>
  );
}

/** `children` over the map, standing on `at`. */
function OnPoint({ map, at, children }: { map: google.maps.Map; at: { lat: number; lng: number }; children: ReactNode }) {
  const [box] = useState(() => {
    const made = document.createElement("div");
    made.style.zIndex = "4";
    made.style.pointerEvents = "none";
    made.addEventListener("contextmenu", (e) => e.stopPropagation());
    return made;
  });
  const { lat, lng } = at;
  useEffect(() => pin(map, box, { lat, lng }, { anchor: "tip" }).remove, [map, box, lat, lng]);
  return createPortal(<div className="pb-5">{children}</div>, box);
}

/** A house, built rather than parsed: the pages take no markup from a string. */
function house(): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const root = document.createElementNS(ns, "svg");
  for (const [k, v] of Object.entries({ viewBox: "0 0 24 24", class: "size-3.5 fill-none stroke-background", "stroke-width": "2.5", "aria-hidden": "true" })) root.setAttribute(k, v);
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", "M3 11 12 4l9 7v9H3z");
  root.append(path);
  return root;
}
