"use client";

import { Badge, Button, Dialog, DialogContent, DialogHeader, DialogTitle } from "@evinvest/uikit";
import { useState } from "react";

import { api, ok } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

import { useReplica } from "../model/context";
import { replica } from "../model/i18n";

/** The top bar's word on a replica: what stays on this machine, what waits to go up, what prod did not take. Nothing elsewhere. */
export function ReplicaChips() {
  const t = useT();
  const here = useReplica();
  const [open, setOpen] = useState(false);
  if (here === null) return null;
  const { state, reload } = here;
  const kept = state.unsynced.filter((s) => s.tables.some((table) => state.accepted.includes(table))).map((s) => s.section);
  const resolve = (tbl: string, pk: string, take: boolean) =>
    ok(api.POST("/replica/conflicts", { body: { tbl, pk, take } })).then(reload, (e: unknown) => notifyFailure(e, t));
  return (
    <div className="mr-2 flex items-center gap-1.5">
      {kept.length > 0 && <Badge tone="warn">{t(replica.notSyncing, "Not syncing: {sections}", { sections: kept.join(", ") })}</Badge>}
      {state.pending > 0 && (
        <span className="text-xs tabular-nums text-ink-soft" title={t(replica.pending, "Rows waiting to go up to prod")}>
          ↑ {state.pending}
        </span>
      )}
      {state.conflicts.length > 0 && (
        <>
          <button type="button" onClick={() => setOpen(true)}>
            <Badge tone="warn">{t(replica.conflicts, "{n} conflict(s)", { n: state.conflicts.length })}</Badge>
          </button>
          <Dialog open={open} onOpenChange={setOpen}>
            <DialogContent>
              <DialogHeader>
                <DialogTitle>{t(replica.conflictsTitle, "Prod did not take these")}</DialogTitle>
              </DialogHeader>
              <ul className="flex flex-col gap-3">
                {state.conflicts.map((c) => (
                  <li key={c.tbl + "/" + c.pk} className="flex flex-col gap-1">
                    <span className="text-sm font-medium">{c.section}</span>
                    <span className="text-xs text-ink-soft">{c.why ?? t(replica.conflictsWhy, "changed on prod since you pulled it")}</span>
                    <div className="flex items-center gap-2">
                      <Button type="button" size="sm" onClick={() => resolve(c.tbl, c.pk, true)}>
                        {t(replica.conflictsTake, "Take prod's")}
                      </Button>
                      <Button type="button" size="sm" variant="ghost" onClick={() => resolve(c.tbl, c.pk, false)}>
                        {t(replica.conflictsKeep, "Keep mine")}
                      </Button>
                      <span className="text-xs text-ink-soft">{t(replica.conflictsTakeNote, "replaces this section here with prod's")}</span>
                    </div>
                  </li>
                ))}
              </ul>
            </DialogContent>
          </Dialog>
        </>
      )}
    </div>
  );
}
