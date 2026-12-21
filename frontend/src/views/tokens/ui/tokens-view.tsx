"use client";

import { Button, Card, CardContent, CardHeader, PageFrame, SectionLabel, Skeleton } from "@evinvest/uikit";
import { useState } from "react";

import { useMe } from "@/entities/session";
import { UsageFigures, held, usd, useTokens, tokens as tokensKeys } from "@/entities/tokens";
import { api, ok } from "@/shared/api";
import type { Ledger, LedgerKind, Wallet } from "@/shared/api/schema";
import { ClaimButton } from "@/features/claim-kickbacks";
import { ViewLink } from "@/shared/lib/location";
import { type T, useLocale, useT, account } from "@/shared/i18n";
import { formatDateTime } from "@/shared/lib/format";
import { useResource } from "@evinvest/api/react";
import { ErrorState } from "@/shared/ui/error-state";
import { MandateOffer } from "@/shared/ui/mandate";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize } from "@/shared/ui/touch";
import { mayOpen } from "@evinvest/views";
import { VIEWS } from "@/shared/api/views";

const PAGE = 50;

const KIND_NAME = {
  accrual: (t) => t(tokensKeys.kind.accrual, "Daily renewal"),
  add: (t) => t(tokensKeys.kind.add, "Added"),
  charge: (t) => t(tokensKeys.kind.charge, "Charge"),
  kickback: (t) => t(tokensKeys.kind.kickback, "Given back"),
  set: (t) => t(tokensKeys.kind.set, "Set"),
} satisfies Record<LedgerKind, (t: T) => string>;

export function TokensView() {
  const t = useT();
  const me = useMe();
  const tokens = useTokens();
  const usage = useResource(api, "/tokens/usage");
  const [ledgerVersion, setLedgerVersion] = useState(0);
  const refresh = () => {
    tokens.reload();
    usage.reload();
    setLedgerVersion((v) => v + 1);
  };

  return (
    <PageFrame
      breakpoint="md"
      title={t(tokensKeys.title, "Tokens")}
      description={t(tokensKeys.description, "What your walks may spend, what is owed back to you, and every change.")}
      width="content"
      actions={
        mayOpen(VIEWS, "admin_tokens", me.permissions) && (
          <Button asChild variant="link" size="sm">
            <ViewLink to={{ view: "admin_tokens", params: {} }}>{t(tokensKeys.admin, "All balances")}</ViewLink>
          </Button>
        )
      }
    >
      <Section title={t(tokensKeys.balance, "Now")}>
        {tokens.status === "loading" && <Skeleton className="h-10 w-48" />}
        {tokens.status === "error" && <ErrorState failure={tokens.failure} onRetry={tokens.reload} />}
        {tokens.status === "ok" && (
          <>
            <span className="text-2xl font-semibold tabular-nums">{usd(held(tokens.data))}</span>
            <p className="text-sm tabular-nums text-ink-soft">{t(tokensKeys.worth, "≈ {n} tokens", { n: Math.round(held(tokens.data) / tokens.data.token_usd_micros) })}</p>
            <WalletLine wallet={tokens.data.wallet} />
            <p className="text-sm tabular-nums text-ink-soft">
              {t(tokensKeys.credits, "{credits} of credits", { credits: usd(tokens.data.credits) })} · {t(account.tokens.renewal, "+{daily} a day, up to {cap}", { daily: usd(tokens.data.daily), cap: usd(tokens.data.cap) })}
            </p>
          </>
        )}
      </Section>
      {tokens.status === "ok" && tokens.data.kickbacks.length > 0 && api.mayCall("post", "/tokens/claim", me.permissions) && (
        <Section title={t(tokensKeys.kickbacks, "Owed back")}>
          <ul className="flex flex-col gap-1 text-sm">
            {tokens.data.kickbacks.map((k) => (
              <li key={k.id} className="flex items-baseline gap-3">
                <span className="tabular-nums text-ink">+{usd(k.amount)}</span>
                <span className="min-w-0 flex-1 truncate text-ink-mid">{k.note ?? k.label ?? k.key}</span>
              </li>
            ))}
          </ul>
          <div>
            <ClaimButton total={tokens.data.kickbacks.reduce((n, k) => n + k.amount, 0)} onClaimed={refresh} />
          </div>
        </Section>
      )}
      <Section title={t(account.usage, "Usage")}>
        {usage.status === "loading" && <Skeleton className="h-24 w-full" />}
        {usage.status === "error" && <ErrorState failure={usage.failure} onRetry={usage.reload} />}
        {usage.status === "ok" && <UsageFigures days={usage.data.days} />}
      </Section>
      <Section title={t(tokensKeys.ledger, "History")}>
        <Ledger key={ledgerVersion} />
      </Section>
    </PageFrame>
  );
}

/** What of their wallet on evinvest.ltd SA reaches. */
function WalletLine({ wallet }: { wallet: Wallet }) {
  const t = useT();
  switch (wallet.state) {
    case "off":
      return null;
    case "unlinked":
      return (
        <p className="flex flex-wrap items-baseline gap-x-2 text-sm text-ink-soft">
          {t(tokensKeys.wallet.unlinked, "SA may not charge your wallet.")}
          <MandateOffer />
        </p>
      );
    case "down":
      return <p className="text-sm text-accent-warn">{t(tokensKeys.wallet.down, "Your wallet does not answer now: {why}", { why: wallet.why })}</p>;
    case "linked":
      return (
        <p className="text-sm tabular-nums text-ink">
          {t(tokensKeys.wallet.allocated, "{n} allocated to SA", { n: usd(wallet.allocated) })}
          {wallet.main !== null && <span className="text-ink-soft"> · {t(tokensKeys.wallet.main, "{n} more of your balance, only for what you start", { n: usd(wallet.main) })}</span>}
        </p>
      );
  }
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <Card className="gap-3 py-4">
      <CardHeader className="px-4">
        <SectionLabel>{title}</SectionLabel>
      </CardHeader>
      <CardContent className="flex flex-col gap-2 px-4">{children}</CardContent>
    </Card>
  );
}

/** Newest first, a page at a time by the API's cursor. */
function Ledger() {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const first = useResource(api, "/tokens/ledger", { params: { query: { limit: PAGE } } });
  const [more, setMore] = useState<Ledger | null>(null);
  const [busy, setBusy] = useState(false);

  if (first.status === "loading") return <Skeleton className="h-24 w-full" />;
  if (first.status === "error") return <ErrorState failure={first.failure} onRetry={first.reload} />;
  const entries = [...first.data.entries, ...(more?.entries ?? [])];
  const next = more ? more.next : first.data.next;

  const loadMore = async (before: number) => {
    setBusy(true);
    try {
      const page = await ok(api.GET("/tokens/ledger", { params: { query: { before, limit: PAGE } } }));
      setMore((m) => ({ ...page, entries: [...(m?.entries ?? []), ...page.entries] }));
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
    }
  };

  if (entries.length === 0) return <p className="text-sm text-ink-soft">{t(tokensKeys.ledger.empty, "Nothing yet.")}</p>;
  return (
    <>
      <ul className="flex flex-col divide-y divide-border text-sm">
        {entries.map((e) => (
          <li key={e.id} className="grid grid-cols-(--grid-ledger-row) items-baseline gap-3 py-1.5">
            <span className={e.delta - e.debited < 0 ? "tabular-nums text-ink-mid" : "tabular-nums text-positive"}>
              {e.delta - e.debited > 0 ? `+${usd(e.delta - e.debited)}` : usd(e.delta - e.debited)}
            </span>
            <span className="min-w-0 truncate text-ink">
              {KIND_NAME[e.kind](t)}
              {(e.label ?? e.note) && <span className="text-ink-soft"> · {e.label ?? e.note}</span>}
              {e.by && <span className="text-ink-soft"> · {e.by}</span>}
              {e.debited > 0 && <span className="text-ink-soft"> · {t(tokensKeys.ledger.debited, "{n} of it from your wallet", { n: usd(e.debited) })}</span>}
            </span>
            <span className="text-xs tabular-nums text-ink-soft">{formatDateTime(e.at, locale)}</span>
          </li>
        ))}
      </ul>
      {next !== null && (
        <div>
          <Button variant="outline" size={button("sm")} disabled={busy} onClick={() => void loadMore(next)}>
            {t(tokensKeys.ledger.more, "More")}
          </Button>
        </div>
      )}
    </>
  );
}
