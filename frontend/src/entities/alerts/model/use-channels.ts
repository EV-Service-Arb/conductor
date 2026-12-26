"use client";

import { useResource } from "@evinvest/api/react";
import { useState } from "react";

import { api, ok } from "@/shared/api";
import type { AlertChannels, Method } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

import { switched } from "./channels";

/** Ticks at every read's start and every accepted press: which of two came first, whenever their answers are rendered. */
let clock = 0;
const startedAt = new WeakMap<AlertChannels, number>();
/** A read `stampedApi` did not fetch counts from where it is first seen. */
function startOf(read: AlertChannels): number {
  const at = startedAt.get(read) ?? ++clock;
  startedAt.set(read, at);
  return at;
}

const get = api.GET as (path: string, init?: unknown) => Promise<{ data?: AlertChannels }>;
/** `useResource` tells nothing of when a read began, so its `GET` notes it. */
const stampedApi = {
  ...api,
  GET: (async (path: string, init?: unknown) => {
    const at = ++clock;
    const answer = await get(path, init);
    if (answer.data !== undefined) startedAt.set(answer.data, at);
    return answer;
  }) as typeof api.GET, // the same call passed through; the generic signature cannot be spelled again
};

/** A press's answer (the expected one while `busy`). */
interface Write {
  answer: AlertChannels;
  busy: boolean;
  /** When it was accepted: a read begun no later may predate it. */
  after: number;
}

export type ChannelsState = ReturnType<typeof useChannelsState>;

/** The caller's channel switches, and a press that shows at once and is taken back if refused. */
export function useChannelsState(onWritten?: () => void) {
  const t = useT();
  const read = useResource(stampedApi, "/alerts/channels");
  const [write, setWrite] = useState<Write | null>(null);
  const data = read.status === "ok" ? read.data : null;
  const began = data === null ? 0 : startOf(data);
  const shown = write !== null && data !== null && began <= write.after ? write.answer : data;

  async function set(method: Method, enabled: boolean) {
    if (shown === null || write?.busy) return;
    setWrite({ answer: switched(shown, method, enabled), busy: true, after: Infinity });
    try {
      const answer = await ok(api.PUT("/alerts/channels/{method}", { params: { path: { method } }, body: { enabled } }));
      setWrite({ answer, busy: false, after: ++clock });
    } catch (e) {
      // as before this press: what was accepted earlier still stands over the reads it did
      setWrite(write);
      notifyFailure(e, t);
    } finally {
      read.reload();
      onWritten?.();
    }
  }

  return { read, shown, busy: write?.busy === true, set };
}
