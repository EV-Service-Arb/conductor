"use client";

import { Button, Card, CardContent, CardHeader, CardTitle, NativeSelect, NativeSelectOption, Skeleton } from "@evinvest/uikit";
import { useResource } from "@evinvest/api/react";

import { api, ok } from "@/shared/api";
import { account, useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

/** The Claude connections and other MCP clients the caller connected, each live until revoked here. */
export function ConnectionsCard() {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const size = useControlSize();
  const held = useResource(api, "/me/connections");
  const act = async (run: () => Promise<unknown>) => {
    try {
      await run();
    } catch (e) {
      notifyFailure(e, t);
    }
    held.reload();
  };
  const levels: [string, string][] = [
    ["ask", t(account.connections.ask, "Ask me first")],
    ["spend", t(account.connections.spend, "Spend on its own")],
    ["act", t(account.connections.act, "Act on its own")],
  ];
  return (
    <Card className="gap-3 py-4">
      <CardHeader className="px-4">
        <CardTitle className="text-xs font-medium uppercase tracking-wide text-ink-soft">{t(account.connections, "Connected apps")}</CardTitle>
      </CardHeader>
      <CardContent className="flex flex-col gap-3 px-4">
        {held.status !== "ok" ? (
          <Skeleton className="h-9 w-full" />
        ) : held.data.connections.length === 0 ? (
          <p className="text-sm text-ink-soft">{t(account.connections.none, "No app is connected.")}</p>
        ) : (
          held.data.connections.map((c) => (
            <div key={c.id} className="flex flex-wrap items-center gap-2 text-sm text-ink">
              <div className="min-w-0 flex-1">
                <div className="truncate font-medium">{c.client ?? t(account.connections.unnamed, "An app")}</div>
                <div className="text-xs text-ink-soft">
                  {t(account.connections.when, "Connected {at}, last used {used}", { at: formatDateTime(c.connected_at, locale), used: formatDateTime(c.used_at, locale) })}
                </div>
              </div>
              <NativeSelect
                size={size}
                value={c.approval}
                onChange={(e) => void act(() => ok(api.PUT("/me/connections/{id}", { params: { path: { id: c.id } }, body: { approval: e.target.value } })))}
              >
                {levels.map(([value, name]) => (
                  <NativeSelectOption key={value} value={value}>
                    {name}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
              <Button variant="outline" size={button("sm")} onClick={() => void act(() => ok(api.DELETE("/me/connections/{id}", { params: { path: { id: c.id } } })))}>
                {t(account.connections.revoke, "Revoke")}
              </Button>
            </div>
          ))
        )}
      </CardContent>
    </Card>
  );
}
