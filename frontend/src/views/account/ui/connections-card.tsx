"use client";

import { Button, Card, CardContent, CardHeader, Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemTitle, NativeSelect, NativeSelectOption, SectionLabel, Skeleton } from "@evinvest/uikit";
import { useResource } from "@evinvest/api/react";

import { api, ok } from "@/shared/api";
import { account, useLocale, useT } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

import { LEVELS } from "../model/levels";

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
  return (
    <Card className="gap-3 py-4">
      <CardHeader className="px-4">
        <SectionLabel>{t(account.connections, "Connected apps")}</SectionLabel>
      </CardHeader>
      <CardContent className="flex flex-col gap-3 px-4">
        {held.status === "error" ? (
          <ErrorState failure={held.failure} onRetry={held.reload} />
        ) : held.status === "loading" ? (
          <Skeleton className="h-9 w-full" />
        ) : held.data.connections.length === 0 ? (
          <p className="text-sm text-ink-soft">{t(account.connections.none, "No app is connected.")}</p>
        ) : (
          <ItemGroup>
            {held.data.connections.map((c) => (
              <Item key={c.id} size="sm" role="listitem" className="px-0">
                <ItemContent className="min-w-48">
                  <ItemTitle>{c.client ?? t(account.connections.unnamed, "An app")}</ItemTitle>
                  <ItemDescription className="text-xs">
                    {t(account.connections.when, "Connected {at}, last used {used}", { at: formatDateTime(c.connected_at, locale), used: formatDateTime(c.used_at, locale) })}
                  </ItemDescription>
                </ItemContent>
                <ItemActions>
                  <NativeSelect
                    size={size}
                    value={c.approval}
                    onChange={(e) => void act(() => ok(api.PUT("/me/connections/{id}", { params: { path: { id: c.id } }, body: { approval: e.target.value } })))}
                  >
                    {LEVELS.map(([value, name]) => (
                      <NativeSelectOption key={value} value={value}>
                        {name(t)}
                      </NativeSelectOption>
                    ))}
                  </NativeSelect>
                  <Button variant="outline" size={button("sm")} onClick={() => void act(() => ok(api.DELETE("/me/connections/{id}", { params: { path: { id: c.id } } })))}>
                    {t(account.connections.revoke, "Revoke")}
                  </Button>
                </ItemActions>
              </Item>
            ))}
          </ItemGroup>
        )}
      </CardContent>
    </Card>
  );
}
