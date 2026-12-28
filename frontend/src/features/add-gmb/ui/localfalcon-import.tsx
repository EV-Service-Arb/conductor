"use client";

import { Button, Checkbox, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, FieldLabel, SectionLabel, cn } from "@evinvest/uikit";
import { useId, useState } from "react";

import { AttachFiles, useGmails } from "@/entities/gmb";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import { Refused, SA_BALANCE_SHORT, api, ok } from "@/shared/api";
import type { LocalFalconRow } from "@/shared/api/schema";
import { type T, useT } from "@/shared/i18n";
import { failureText } from "@/shared/ui/failure-text";
import { FundOffer } from "@/shared/ui/fund";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

import { add as addKeys } from "../model/i18n";
import { GmailSelect } from "./gmail-select";

type As = LocalFalconRow["landing"]["as"];

const GROUPS: readonly { as: As; heading: (t: T) => string }[] = [
  { as: "new", heading: (t) => t(addKeys.localfalcon.new, "New: added as verified GBPs") },
  { as: "yours", heading: (t) => t(addKeys.localfalcon.yours, "Yours already") },
  { as: "trashed", heading: (t) => t(addKeys.localfalcon.trashed, "In your trash: restore them there") },
  { as: "others", heading: (t) => t(addKeys.localfalcon.others, "Another person manages these") },
  { as: "not_a_place", heading: (t) => t(addKeys.localfalcon.notAPlace, "Not a Google place id") },
];

/**
 * A file out of LocalFalcon read against the caller's GBPs, nothing written; the new places they tick are added
 * under the gmail they pick, each as Add a GBP adds a verified one, for its Places lookup. Open while mounted.
 */
export function LocalFalconImport({ onClose }: { onClose: () => void }) {
  const t = useT();
  const button = useButtonSize();
  const id = useId();
  const gmails = useGmails();
  const held = useTokens();
  const spend = useSpendConfirm();
  const [rows, setRows] = useState<LocalFalconRow[] | null>(null);
  const [ticked, setTicked] = useState<ReadonlySet<string>>(new Set());
  const [gmail, setGmail] = useState<number | null>(null);
  // a place added: null, else why it was refused
  const [landed, setLanded] = useState<ReadonlyMap<string, string | null>>(new Map());
  const [busy, setBusy] = useState(false);
  const [short, setShort] = useState(false);

  const read = async ([picked]: File[]) => {
    setBusy(true);
    try {
      setRows((await ok(api.POST("/gmbs/localfalcon/read", { body: { file: await picked!.text() } }))).rows);
      setTicked(new Set());
      setLanded(new Map());
      setShort(false);
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
    }
  };

  const fresh = (rows ?? []).filter((r) => r.landing.as === "new" && !landed.has(r.place_id));
  const chosen = fresh.filter((r) => ticked.has(r.place_id)).map((r) => r.place_id);
  const why = chosen.length === 0 ? t(addKeys.localfalcon.untick, "Tick the new places to add") : gmail === null ? t(addKeys.localfalcon.noGmail, "Pick the gmail that manages them") : null;
  const price = held.status === "ok" ? held.data.prices["places.details"] : undefined;
  const cost = price === undefined ? undefined : chosen.length * price;

  const land = () =>
    void spend.ask(cost, async () => {
      if (gmail === null) throw new Error("added before a gmail is picked");
      setBusy(true);
      setShort(false);
      for (const place of chosen) {
        try {
          await ok(api.POST("/gmails/{id}/gmbs", { params: { path: { id: gmail } }, body: { place_id: place, state: "verified" } }));
          setLanded((l) => new Map(l).set(place, null));
        } catch (e) {
          if (!(e instanceof Refused)) {
            notifyFailure(e, t);
            break;
          }
          setLanded((l) => new Map(l).set(place, failureText(e.failure, t)));
          // no later place can be paid for either
          if (e.failure.code === SA_BALANCE_SHORT) setShort(true);
          if (e.failure.code === "unaffordable" || e.failure.code === SA_BALANCE_SHORT) break;
        }
      }
      setBusy(false);
      gmails.reload();
    });

  const nameOf = (r: LocalFalconRow) => (r.landing.as === "yours" && gmails.status === "ok" ? (gmails.data.gmbs.find((b) => b.id === (r.landing as { gmb: number }).gmb)?.name ?? r.name) : r.name);
  const title = t(addKeys.localfalcon, "Import from LocalFalcon");
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-h-[90dvh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{t(addKeys.localfalcon.hint, "A CSV out of LocalFalcon with a Place ID column, or a place id a line. Nothing is added until you add it.")}</DialogDescription>
        </DialogHeader>
        <AttachFiles busy={busy} label={t(addKeys.localfalcon.pick, "Choose a file")} accept=".csv,.txt,text/csv,text/plain" onFiles={(files) => void read(files)} />
        {rows !== null && rows.length === 0 && <p className="text-sm text-ink-soft">{t(addKeys.localfalcon.empty, "No place in this file.")}</p>}
        {rows !== null &&
          GROUPS.map(({ as, heading }) => {
            const of = rows.filter((r) => r.landing.as === as);
            if (of.length === 0) return null;
            const open = as === "new" ? of.filter((r) => !landed.has(r.place_id)) : [];
            const all = open.length > 0 && open.every((r) => ticked.has(r.place_id));
            return (
              <section key={as} aria-label={heading(t)} className="flex flex-col gap-1">
                <SectionLabel as="h3" className="flex items-center gap-2">
                  {as === "new" && open.length > 0 && <Checkbox aria-label={t(addKeys.localfalcon.all, "All new")} checked={all} onCheckedChange={(v) => setTicked(v === true ? new Set(open.map((r) => r.place_id)) : new Set())} />}
                  {heading(t)} · {of.length}
                </SectionLabel>
                <ul className="flex flex-col">
                  {of.map((r) => {
                    const outcome = landed.get(r.place_id);
                    return (
                      <li key={r.place_id} className="flex items-start gap-2 py-1 text-sm">
                        {as === "new" && outcome === undefined && (
                          <Checkbox
                            id={`${id}-${r.place_id}`}
                            className="mt-0.5"
                            checked={ticked.has(r.place_id)}
                            onCheckedChange={(v) => setTicked((s) => (v === true ? new Set(s).add(r.place_id) : new Set([...s].filter((p) => p !== r.place_id))))}
                          />
                        )}
                        <label htmlFor={`${id}-${r.place_id}`} className="min-w-0 flex-1">
                          <span className="block wrap-anywhere text-ink">{nameOf(r) ?? r.place_id}</span>
                          <span className="block wrap-anywhere text-xs text-ink-soft">{[r.address, nameOf(r) === null ? null : r.place_id].filter(Boolean).join(" · ")}</span>
                          {outcome !== undefined && <span className={cn("block text-xs", outcome === null ? "text-positive" : "text-accent-error")}>{outcome ?? t(addKeys.localfalcon.added, "Added")}</span>}
                        </label>
                      </li>
                    );
                  })}
                </ul>
              </section>
            );
          })}
        {fresh.length > 0 && (
          <Field className="flex flex-col gap-1">
            <FieldLabel>{t(addKeys.localfalcon.gmail, "The gmail that manages them")}</FieldLabel>
            <GmailSelect value={gmail} onPick={setGmail} />
          </Field>
        )}
        {short && <FundOffer onGo={onClose} />}
        <DialogFooter>
          {fresh.length > 0 ? (
            <Button size={button()} disabled={busy || cost === undefined || why !== null} {...(why !== null && { disabledReason: why })} onClick={land}>
              {cost === undefined ? t(addKeys.localfalcon.addNone, "Add") : t(addKeys.localfalcon.add, "Add {n} · at most {cost}", { n: chosen.length, cost: usd(cost) })}
            </Button>
          ) : (
            <Button size={button()} variant="outline" onClick={onClose}>
              {t(addKeys.localfalcon.done, "Done")}
            </Button>
          )}
        </DialogFooter>
        {spend.dialog}
      </DialogContent>
    </Dialog>
  );
}
