"use client";

import { useResource } from "@evinvest/api/react";
import { useState } from "react";

import { api, ok } from "@/shared/api";
import type { AlertChannels, Method } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

import { switched } from "./channels";

/** A press's answer (the expected one while `busy`), and the reads it stands over. */
interface Write {
  /** Those seen up to its answer: any of them may predate it. The `reload` after it drops the ones still in flight. */
  over: Set<AlertChannels>;
  answer: AlertChannels;
  busy: boolean;
}

export type ChannelsState = ReturnType<typeof useAlertChannels>;

/** The caller's channel switches, and a press that shows at once and is taken back if refused. */
export function useAlertChannels(onWritten?: () => void) {
  const t = useT();
  const read = useResource(api, "/alerts/channels");
  const [write, setWrite] = useState<Write | null>(null);
  const data = read.status === "ok" ? read.data : null;
  if (write?.busy && data !== null) write.over.add(data);
  const shown = write !== null && (write.busy || (data !== null && write.over.has(data))) ? write.answer : data;

  async function set(method: Method, enabled: boolean) {
    if (data === null || shown === null || write?.busy) return;
    const over = new Set([data]);
    setWrite({ over, answer: switched(shown, method, enabled), busy: true });
    try {
      const answer = await ok(api.PUT("/alerts/channels/{method}", { params: { path: { method } }, body: { enabled } }));
      setWrite({ over, answer, busy: false });
    } catch (e) {
      // back to what was accepted before this press: the read may not have caught up with it
      setWrite({ over: new Set([data]), answer: shown, busy: false });
      notifyFailure(e, t);
    } finally {
      read.reload();
      onWritten?.();
    }
  }

  return { read, shown, busy: write?.busy === true, set };
}
