"use client";

import { Hotbar, type HotbarAction, StatusItem, type StatusTone, useBinding, useKeymap } from "@evinvest/uikit";
import { ArrowDown, Crosshair, Layers, MapPin, Maximize2, Satellite } from "lucide-react";

import { closeWindow, floatWindow, hideWindow, subjectOf, useOpenWindows, useShown , openWindow } from "@/entities/gmb";
import { mail } from "@/entities/mail";
import { useAt } from "@/shared/lib/location";

import { type T, useT, hotbar, placement } from "@/shared/i18n";
import { live as liveKeys } from "../model/i18n";
import { type LiveStatus, useLiveStatus } from "@evinvest/api/react";
import { useTakeover } from "@/features/alert-live";
import { RunningBrowsers } from "@/features/browser-session";
import { RunningScans, usePinnedScans } from "@/features/rank-scan";
import { MapPanel, MapPreview, setMapPanelOpen, useMapPanelOpen } from "@/features/placement-overlay";
import { setBase, showPlaces, useBase, usePlacesShown } from "@/shared/map";
import { FACES, useTrackOpen, useWindowLabel } from "@/views/windows";

const LIVE_NAME = {
  live: (t) => t(liveKeys.live, "Live"),
  connecting: (t) => t(liveKeys.connecting, "Connecting"),
  reconnecting: (t) => t(liveKeys.reconnecting, "Reconnecting"),
  offline: (t) => t(liveKeys.offline, "Offline"),
  paused: (t) => t(liveKeys.paused, "Paused"),
  closed: (t) => t(liveKeys.closed, "Disconnected"),
} satisfies Record<LiveStatus, (t: T) => string>;

const LIVE_TONE: Record<LiveStatus, StatusTone> = { live: "positive", connecting: "neutral", reconnecting: "warn", offline: "error", paused: "muted", closed: "error" };

/** The strip along the bottom of every signed-in screen: the screen's actions, then the windows this tab has open, and how it is connected. */
export function PanelHotbar() {
  const live = useLiveStatus();
  const t = useT();
  const places = usePlacesShown();
  const at = useAt();
  const onMap = at.view === "home";
  const shown = useShown();
  const open = useOpenWindows();
  const label = useWindowLabel();
  useTrackOpen();
  const takeover = useTakeover();
  const keymap = useKeymap();
  const satellite = useBase() === "satellite";
  const togglePlaces = () => showPlaces(!places);
  const toggleBase = () => setBase(satellite ? "schematic" : "satellite");
  useBinding({ on: { key: "p" }, id: "places", run: { label: t(hotbar.places, "Google's places"), run: onMap ? togglePlaces : null } });
  useBinding({ on: { key: "b" }, id: "base", run: { label: t(hotbar.base, "Satellite"), run: onMap ? toggleBase : null } });
  // shown over the map: pressed, a click hides it; hidden: a click shows it again; as its page: a click floats it back
  const windows: HotbarAction[] = open.map((k) => {
    const here = shown !== null && subjectOf(shown.key) === subjectOf(k) ? shown : null;
    return {
      id: `window:${subjectOf(k)}`,
      label: label(k),
      icon: here?.page ? Maximize2 : FACES[k.kind].icon,
      pressed: here !== null && !here.page,
      onSelect: () => (here !== null && !here.page ? hideWindow() : floatWindow(here?.key ?? k)),
      onClose: () => closeWindow(k),
    };
  });
  const mapOpen = useMapPanelOpen();
  const pinned = usePinnedScans();
  const actions: HotbarAction[] = [
    ...(onMap
      ? [
          { id: "map", label: t(placement.title, "Map"), icon: Layers, panel: <MapPanel />, open: mapOpen, onOpenChange: setMapPanelOpen, preview: <MapPreview /> },
          { id: "base", label: t(hotbar.base, "Satellite"), icon: Satellite, binding: "base", pressed: satellite, onSelect: toggleBase },
          { id: "places", label: t(hotbar.places, "Google's places"), icon: MapPin, binding: "places", pressed: places, onSelect: togglePlaces },
          { id: "scan-area", label: t(hotbar.scanArea, "Scan this area"), icon: Crosshair, onSelect: () => openWindow({ kind: "scans", at: "area" }) },
        ]
      : []),
    // the email view's
    ...(keymap.bound.has("mail-next") ? [{ id: "mail-next", label: t(mail.next, "Next thread"), icon: ArrowDown, binding: "mail-next", onSelect: () => keymap.run("mail-next") }] : []),
    ...pinned,
    ...windows.filter((w) => w.id !== "window:kit:"),
  ];
  return (
    <Hotbar
      actions={actions}
      {...(takeover !== undefined && { takeover })}
      status={
        <>
          <RunningBrowsers />
          <RunningScans />
          {live !== null && <StatusItem tone={LIVE_TONE[live]}>{LIVE_NAME[live](t)}</StatusItem>}
        </>
      }
      labels={{ region: t(hotbar, "Hotbar"), customize: t(hotbar.customize, "Customize"), title: t(hotbar.title, "Customize hotbar"), description: t(hotbar.description, "Pinned actions show in the bar."), reset: t(hotbar.reset, "Reset to default"), done: t(hotbar.done, "Done"), hide: t(hotbar.hide, "Hide from hotbar") }}
    />
  );
}
