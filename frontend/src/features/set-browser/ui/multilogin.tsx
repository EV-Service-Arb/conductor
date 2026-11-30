"use client";

import { useResource } from "@evinvest/api/react";
import { Badge, Button, Card, CardContent, Field, FieldLabel, Input, NativeSelect, NativeSelectOption, toast } from "@evinvest/uikit";
import { Smartphone } from "lucide-react";
import { useId, useState } from "react";

import { browser as browserKeys } from "@/entities/gmb";
import { api, ok } from "@/shared/api";
import type { OwnMultilogin } from "@/shared/api/schema";
import { useLocale, useT, account } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

/** The person's own Multilogin, on their profile: every gmail's cloud phone and Multilogin browser runs on it. */
export function MultiloginCard() {
  const t = useT();
  const own = useResource(api, "/me/multilogin");
  if (own.status !== "ok") return null;
  return (
    <Card className="gap-3 py-4">
      <CardContent className="flex flex-col gap-3 px-4">
        <header className="flex items-center gap-2">
          <Smartphone aria-hidden className="size-4 text-ink-soft" />
          <h3 className="flex-1 text-sm font-semibold text-ink">{t(browserKeys.multilogin.title, "Multilogin")}</h3>
          {own.data !== null && <Badge tone="positive">{t(browserKeys.multilogin.connected, "Connected")}</Badge>}
        </header>
        <MultiloginAccount own={own.data} onChanged={own.reload} />
      </CardContent>
    </Card>
  );
}

/** Connected: its account; else the automation token to paste. */
export function MultiloginAccount({ own, onChanged }: { own: OwnMultilogin | null; onChanged: () => void }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const act = async (run: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await run();
      setToken("");
      onChanged();
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
    }
  };
  if (own !== null)
    return (
      <div className="flex flex-col gap-2">
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
          <dt className="text-ink-soft">{t(browserKeys.multilogin.account, "Account")}</dt>
          <dd className="truncate text-right text-ink">{own.workspace}</dd>
          <dt className="text-ink-soft">{t(browserKeys.multilogin.since, "Since")}</dt>
          <dd className="text-right text-ink-soft">{formatDateTime(own.set_at, locale)}</dd>
        </dl>
        <Button className="self-start" variant="ghost" size={button("sm")} disabled={busy} onClick={() => void act(() => ok(api.DELETE("/me/multilogin")))}>
          {t(browserKeys.multilogin.disconnect, "Disconnect")}
        </Button>
      </div>
    );
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void act(async () => {
          await ok(api.PUT("/me/multilogin", { body: { token: token.trim() } }));
          toast.positive(t(browserKeys.multilogin.done, "Your Multilogin is connected: your gmails' phones run on it"));
        });
      }}
    >
      <p className="text-xs text-ink-soft">{t(browserKeys.multilogin.how, "Your own Multilogin runs your gmails' cloud phones and Multilogin browsers, on your plan. Paste an automation token: Multilogin → Settings → API.")}</p>
      <div className="flex gap-2">
        <Input type="password" value={token} onChange={(e) => setToken(e.target.value)} autoComplete="off" spellCheck={false} aria-label={t(browserKeys.multilogin.token, "Automation token")} placeholder="eyJ…" />
        <Button type="submit" size={button("sm")} disabled={busy || token.trim() === ""}>
          {t(account.connect, "Connect")}
        </Button>
      </div>
    </form>
  );
}

/** A phone already in the person's Multilogin, taken as it is; "" a new one, its model drawn. */
export function OwnPhonePicker({ value, onChange }: { value: string; onChange: (id: string) => void }) {
  const t = useT();
  const id = useId();
  const size = useControlSize();
  const phones = useResource(api, "/me/multilogin/phones");
  return (
    <Field>
      <FieldLabel htmlFor={`${id}-phone`}>{t(browserKeys.multilogin.phone, "Phone")}</FieldLabel>
      <NativeSelect id={`${id}-phone`} size={size} value={value} disabled={phones.status !== "ok"} onChange={(e) => onChange(e.target.value)}>
        <NativeSelectOption value="">{t(browserKeys.multilogin.newPhone, "A new one, its model drawn")}</NativeSelectOption>
        {phones.status === "ok" &&
          phones.data.map((p) => (
            <NativeSelectOption key={p.id} value={p.id} disabled={p.taken}>
              {[p.name, p.model, p.country].join(" · ")}
              {p.taken ? ` (${t(browserKeys.multilogin.taken, "in use")})` : ""}
            </NativeSelectOption>
          ))}
      </NativeSelect>
    </Field>
  );
}
