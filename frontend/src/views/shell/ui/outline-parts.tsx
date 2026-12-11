"use client";

import { Button, IconButton } from "@evinvest/uikit";
import { Trash2, X } from "lucide-react";

import { select, useTrash, gmbs } from "@/entities/gmb";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";

export const ROW = "group flex min-w-0 items-center gap-1 rounded-md pr-1 text-sm hover:bg-hover";
/** Shown on the row's hover or focus only, so the names keep the width. */
export const ON_HOVER = "hidden group-hover:flex group-focus-within:flex";

/** Removes to the trash, re-read after so its button flashes the new count. */
export function useRemove(onRemoved: () => void): (remove: () => Promise<void>) => Promise<void> {
  const t = useT();
  const trash = useTrash();
  return async (remove) => {
    try {
      await remove();
    } catch (e) {
      notifyFailure(e, t);
      return;
    }
    onRemoved();
    trash.reload();
  };
}

export function Remove({ title, remove, onRemoved }: { title: string; remove: () => Promise<void>; onRemoved: () => void }) {
  const button = useButtonSize();
  const run = useRemove(onRemoved);
  return (
    <Button variant="ghost" size={button("sm")} icon aria-label={title} title={title} onClick={() => void run(remove)}>
      <Trash2 aria-hidden />
    </Button>
  );
}

export function ResetSelection() {
  const t = useT();
  return (
    <IconButton size="sm" onClick={() => select(null)} aria-label={t(gmbs.reset, "Reset selection")} tooltip={t(gmbs.reset, "Reset selection")}>
      <X aria-hidden />
    </IconButton>
  );
}
