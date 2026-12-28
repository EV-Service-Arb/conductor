"use client";

import { PANEL } from "@config";
import { Button } from "@evinvest/uikit";

import { state, useT } from "@/shared/i18n";
import { ViewLink } from "@/shared/lib/location";

/** Where the caller moves money from their main balance to their SA account: banking's element on the wallet page. */
export function FundOffer({ onGo }: { onGo?: () => void }) {
  const t = useT();
  if (!PANEL.walletPage) return null;
  return (
    <Button asChild variant="link" size="sm" className="h-auto px-0">
      <ViewLink to={{ view: "wallet", params: {} }} {...(onGo && { onClick: onGo })}>
        {t(state.fund, "Move money to your SA account")}
      </ViewLink>
    </Button>
  );
}
