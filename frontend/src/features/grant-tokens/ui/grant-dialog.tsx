"use client";

import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Field,
  FieldLabel,
  Input,
  ToggleGroup,
  ToggleGroupItem,
  toast,
} from "@evinvest/uikit";
import { useId, useState } from "react";

import { micros, tokens, usd } from "@/entities/tokens";
import { api, ok } from "@/shared/api";
import type { BalanceChange, TokenHolder } from "@/shared/api/schema";
import { type T, useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

type Mode = "set" | "add" | "grant";

/** In millionths of a dollar of credits: set ≥ 0, add ≥ 1, grant ≥ 1 with a note; a grant is owed, for them to claim. */
const MODE_NAME = {
  set: (t) => t(tokens.grant.mode.set, "Set to"),
  add: (t) => t(tokens.grant.mode.add, "Add"),
  grant: (t) => t(tokens.grant.mode.grant, "Owe back"),
} satisfies Record<Mode, (t: T) => string>;

function changeOf(mode: Mode, n: number | undefined, note: string): BalanceChange | null {
  if (n === undefined) return null;
  const said = note.trim();
  const noted = said ? { note: said } : {};
  if (mode === "set") return n >= 0 ? { set: n, ...noted } : null;
  if (mode === "add") return n >= 1 ? { add: n, ...noted } : null;
  return n >= 1 && said ? { grant: n, note: said } : null;
}

export function GrantDialog({ holder, onClose, onDone }: { holder: TokenHolder; onClose: () => void; onDone: () => void }) {
  const t = useT();
  const button = useButtonSize();
  const size = useControlSize();
  const id = useId();
  const [mode, setMode] = useState<Mode>("add");
  const [amount, setAmount] = useState("");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const change = changeOf(mode, micros(amount), note);

  const submit = async (c: BalanceChange) => {
    setBusy(true);
    try {
      const { balance } = await ok(api.POST("/admin/tokens/{user_id}", { params: { path: { user_id: holder.user_id } }, body: c }));
      toast.positive(t(tokens.grant.done, "Now {n} of credits", { n: usd(balance) }));
      onDone();
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            if (change) void submit(change);
          }}
        >
          <DialogHeader>
            <DialogTitle>{t(tokens.grant.title, "Credits of {who}", { who: holder.email })}</DialogTitle>
            <DialogDescription>{t(tokens.grant.held, "{n} of credits", { n: usd(holder.balance) })}</DialogDescription>
          </DialogHeader>
          <ToggleGroup type="single" variant="outline" value={mode} onValueChange={(v) => v && setMode(v as Mode)}>
            {(["set", "add", "grant"] as const).map((m) => (
              <ToggleGroupItem key={m} value={m}>
                {MODE_NAME[m](t)}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          <Field className="flex flex-col gap-1">
            <FieldLabel htmlFor={`${id}-amount`}>{t(tokens.grant.amount, "Dollars")}</FieldLabel>
            <Input id={`${id}-amount`} type="number" inputMode="decimal" min={0} step="any" size={size} value={amount} onChange={(e) => setAmount(e.target.value)} />
          </Field>
          <Field className="flex flex-col gap-1">
            <FieldLabel htmlFor={`${id}-note`}>{(mode === "grant" ? t(tokens.grant.note.required, "What it is for") : t(tokens.grant.note, "Note (optional)"))}</FieldLabel>
            <Input id={`${id}-note`} size={size} value={note} onChange={(e) => setNote(e.target.value)} />
          </Field>
          <DialogFooter>
            <Button type="submit" size={button()} disabled={busy || change === null}>
              {t(tokens.grant.submit, "Apply")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
