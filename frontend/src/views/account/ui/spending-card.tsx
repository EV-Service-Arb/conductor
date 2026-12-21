"use client";

import { Card, CardContent, CardHeader, Input, SectionLabel, Skeleton } from "@evinvest/uikit";
import { useState } from "react";

import { micros, tokens as keys, useTokens } from "@/entities/tokens";
import { api, ok } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { useControlSize } from "@/shared/ui/touch";

/** Above what cost an action asks first. */
export function SpendingCard() {
  const t = useT();
  const held = useTokens();
  return (
    <Card className="gap-3 py-4">
      <CardHeader className="px-4">
        <SectionLabel>{t(keys.spending, "Spending")}</SectionLabel>
      </CardHeader>
      <CardContent className="px-4">{held.status === "ok" ? <ConfirmAbove set={held.data.confirm_above} onSet={held.reload} /> : <Skeleton className="h-9 w-full" />}</CardContent>
    </Card>
  );
}

function ConfirmAbove({ set, onSet }: { set: number; onSet: () => void }) {
  const t = useT();
  const size = useControlSize();
  const shown = String(set / 1e6);
  const [typed, setTyped] = useState(shown);
  const save = async () => {
    const n = micros(typed);
    if (n === undefined || n === set) return setTyped(shown);
    try {
      await ok(api.PUT("/tokens/settings", { body: { confirm_above: n } }));
    } catch (e) {
      notifyFailure(e, t);
      setTyped(shown);
    }
    onSet();
  };
  return (
    <label className="flex flex-wrap items-center gap-2 text-sm text-ink">
      {t(keys.confirmAbove.before, "Ask before an action costing more than $")}
      <Input size={size} type="number" min={0} step="any" inputMode="decimal" value={typed} onChange={(e) => setTyped(e.target.value)} onBlur={() => void save()} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} className="w-24 tabular-nums" />
    </label>
  );
}
