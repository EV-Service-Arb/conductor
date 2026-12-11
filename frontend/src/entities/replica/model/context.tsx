"use client";

import { useResource } from "@evinvest/api/react";
import { AlertDialog, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle, Button, toast } from "@evinvest/uikit";
import { type ReactNode, createContext, useContext, useEffect, useRef, useState } from "react";

import { api, ok } from "@/shared/api";
import type { ReplicaState } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

import { replica } from "./i18n";

interface Context {
  state: ReplicaState;
  reload: () => void;
}

const ReplicaContext = createContext<Context | null>(null);

/** Null on a conductor that is no replica (it answers 404): nothing of this entity shows there. */
export const useReplica = (): Context | null => useContext(ReplicaContext);

const TOAST_EVERY_MS = 10_000;
const OWN_TABLES = new Set(["replica_unsynced", "replica_accepted", "upstream_outbox"]);

/** A topic is "<service>.<table>". */
const tableOf = (topic: string) => topic.slice(topic.lastIndexOf(".") + 1);

/** The replica's state for the whole shell, and the one thing it blocks: writing on while tables do not sync, unagreed. */
export function ReplicaProvider({ children }: { children: ReactNode }) {
  const t = useT();
  const read = useResource(api, "/replica/state");
  const { reload } = read;
  const state = read.status === "ok" ? read.data : null;
  const [quit, setQuit] = useState(false);
  const latest = useRef(state);
  useEffect(() => {
    latest.current = state;
  });
  const told = useRef(new Map<string, number>());
  useEffect(() => {
    // "ev:live" is @evinvest/api's relay of the page's socket on window; its readers take a Response, which this one has no use of
    const onLive = (e: Event) => {
      const signal = (e as CustomEvent<{ type: string; topic?: string }>).detail;
      if (signal.type !== "changed" || signal.topic === undefined) return;
      const table = tableOf(signal.topic);
      if (OWN_TABLES.has(table)) return reload();
      const now = latest.current;
      if (now === null || !now.accepted.includes(table)) return;
      const section = now.unsynced.find((s) => s.tables.includes(table));
      if (section === undefined) return;
      const last = told.current.get(section.section);
      if (last !== undefined && Date.now() - last < TOAST_EVERY_MS) return;
      told.current.set(section.section, Date.now());
      toast.info(t(replica.stays, "This change to {section} stays on this machine", { section: section.section }));
    };
    window.addEventListener("ev:live", onLive);
    return () => window.removeEventListener("ev:live", onLive);
  }, [reload, t]);

  if (state === null) return children;
  if (quit) return <p className="grid h-svh place-items-center text-lg">{t(replica.stop, "Stop the dev conductor (Ctrl-C)")}</p>;
  const loose = state.unsynced.flatMap((s) => s.tables).filter((table) => !state.accepted.includes(table));
  return (
    <ReplicaContext value={{ state, reload }}>
      {children}
      <AlertDialog open={loose.length > 0}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle className="font-mono">{t(replica.rev, "prod {rev}", { rev: state.rev?.slice(0, 7) ?? t(replica.unknown, "unknown build") })}</AlertDialogTitle>
            <AlertDialogDescription>{t(replica.wont, "Changes to these won't sync with prod:")}</AlertDialogDescription>
          </AlertDialogHeader>
          <ul className="list-disc pl-5 text-sm">
            {state.unsynced
              .filter((s) => s.tables.some((table) => loose.includes(table)))
              .map((s) => (
                <li key={s.section}>{s.section}</li>
              ))}
          </ul>
          <AlertDialogFooter>
            <Button type="button" variant="ghost" onClick={() => setQuit(true)}>
              {t(replica.quit, "Quit")}
            </Button>
            <Button
              type="button"
              onClick={() =>
                ok(api.PUT("/replica/accepted", { body: { tables: state.unsynced.flatMap((s) => s.tables) } })).then(reload, (e: unknown) => notifyFailure(e, t))
              }
            >
              {t(replica.continue, "Continue without syncing them")}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </ReplicaContext>
  );
}
