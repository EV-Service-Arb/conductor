"use client";

import { Button, Card, CardContent, CardHeader, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Input, Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemTitle, NativeSelect, NativeSelectOption, SectionLabel, Skeleton } from "@evinvest/uikit";
import { useResource } from "@evinvest/api/react";
import { useState } from "react";

import { api, ok } from "@/shared/api";
import type { MadeApiKey } from "@/shared/api/schema";
import { account, useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { ViewLink } from "@/shared/lib/location";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

import { LEVELS } from "../model/levels";

/** The caller's API keys: each their own bearer for scripts and other apps, held by its level, live until revoked here. */
export function KeysCard() {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const size = useControlSize();
  const held = useResource(api, "/me/keys");
  const [name, setName] = useState("");
  const [approval, setApproval] = useState("ask");
  const [made, setMade] = useState<MadeApiKey | null>(null);
  const [copied, setCopied] = useState(false);
  const act = async (run: () => Promise<unknown>) => {
    try {
      await run();
    } catch (e) {
      notifyFailure(e, t);
    }
    held.reload();
  };
  const make = () =>
    act(async () => {
      setMade(await ok(api.POST("/me/keys", { body: { name: name.trim(), approval } })));
      setName("");
    });
  const level = (value: string, onChange: (v: string) => void, label: string) => (
    <div className="w-44">
      <NativeSelect size={size} value={value} aria-label={label} onChange={(e) => onChange(e.target.value)}>
        {LEVELS.map(([v, n]) => (
          <NativeSelectOption key={v} value={v}>
            {n(t)}
          </NativeSelectOption>
        ))}
      </NativeSelect>
    </div>
  );
  return (
    <Card className="gap-3 py-4">
      <CardHeader className="px-4">
        <SectionLabel>{t(account.keys, "API keys")}</SectionLabel>
      </CardHeader>
      <CardContent className="flex flex-col gap-3 px-4">
        <p className="text-sm text-ink-soft">
          {t(account.keys.hint, "A key lets a script, n8n, Zapier or a CRM act as you: on the API as Authorization: Bearer, and on the MCP server. What its level holds waits in your alerts until you run it.")}{" "}
          <ViewLink className="underline" to={{ view: "api_docs", params: {} }}>
            {t(account.keys.docs, "API docs")}
          </ViewLink>
          {" · "}
          <ViewLink className="underline" to={{ view: "connect", params: {} }}>
            {t(account.keys.connect, "Connect an AI")}
          </ViewLink>
        </p>
        {held.status === "error" ? (
          <ErrorState failure={held.failure} onRetry={held.reload} />
        ) : held.status === "loading" ? (
          <Skeleton className="h-9 w-full" />
        ) : (
          <ItemGroup>
            {held.data.keys.map((k) => (
              <Item key={k.id} size="sm" role="listitem" className="px-0">
                <ItemContent className="min-w-48">
                  <ItemTitle>
                    {k.name} <span className="font-mono text-xs font-normal text-ink-soft">sa_key_…{k.tail}</span>
                  </ItemTitle>
                  <ItemDescription className="text-xs">
                    {k.used_at === null
                      ? t(account.keys.made, "Made {at}, never used", { at: formatDateTime(k.created_at, locale) })
                      : t(account.keys.used, "Made {at}, last used {used}", { at: formatDateTime(k.created_at, locale), used: formatDateTime(k.used_at, locale) })}
                  </ItemDescription>
                </ItemContent>
                <ItemActions>
                  {level(k.approval, (v) => void act(() => ok(api.PUT("/me/keys/{id}", { params: { path: { id: k.id } }, body: { approval: v } }))), t(account.keys.level, "Before it acts"))}
                  <Button variant="outline" size={button("sm")} onClick={() => void act(() => ok(api.DELETE("/me/keys/{id}", { params: { path: { id: k.id } } })))}>
                    {t(account.connections.revoke, "Revoke")}
                  </Button>
                </ItemActions>
              </Item>
            ))}
          </ItemGroup>
        )}
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void make();
          }}
        >
          <Input size={size} value={name} onChange={(e) => setName(e.target.value)} maxLength={100} placeholder={t(account.keys.name, "What uses it: n8n")} aria-label={t(account.keys.name, "What uses it: n8n")} className="min-w-48 flex-1" />
          {level(approval, setApproval, t(account.keys.level, "Before it acts"))}
          <Button type="submit" size={button("sm")} disabled={name.trim() === ""}>
            {t(account.keys.make, "Make a key")}
          </Button>
        </form>
      </CardContent>
      <Dialog
        open={made !== null}
        onOpenChange={(open) => {
          if (!open) {
            setMade(null);
            setCopied(false);
          }
        }}
      >
        <DialogContent showCloseButton={false}>
          <DialogHeader>
            <DialogTitle>{t(account.keys.shown.title, "Key for {name}", { name: made?.name ?? "" })}</DialogTitle>
            <DialogDescription>{t(account.keys.shown.body, "Shown once. Put it where the app keeps secrets now; it cannot be shown again.")}</DialogDescription>
          </DialogHeader>
          <code className="block break-all rounded-panel border border-border bg-muted p-3 font-mono text-sm text-ink select-all">{made?.key}</code>
          <DialogFooter>
            <Button variant="outline" size={button()} onClick={() => made !== null && void navigator.clipboard.writeText(made.key).then(() => setCopied(true))}>
              {copied ? t(account.keys.shown.copied, "Copied") : t(account.keys.shown.copy, "Copy")}
            </Button>
            <Button
              size={button()}
              onClick={() => {
                setMade(null);
                setCopied(false);
              }}
            >
              {t(account.keys.shown.done, "I saved it")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  );
}
