"use client";

import { useResource } from "@evinvest/api/react";
import { Button } from "@evinvest/uikit";

import { api } from "@/shared/api";
import { state, useT } from "@/shared/i18n";

/** Where the caller lets SA charge their wallet, while it may not; nothing otherwise. */
export function MandateOffer() {
  const tokens = useResource(api, "/tokens");
  if (tokens.status !== "ok" || tokens.data.wallet.state !== "unlinked") return null;
  return <GrantLink />;
}

// asked only once the offer shows: each read asks banking for a mandate request
function GrantLink() {
  const t = useT();
  const mandate = useResource(api, "/wallet/mandate");
  if (mandate.status !== "ok") return null;
  return (
    <Button asChild variant="link" size="sm" className="h-auto px-0">
      <a href={mandate.data.grant_url} target="_blank" rel="noopener noreferrer">
        {t(state.mandate, "Let SA charge your wallet")}
      </a>
    </Button>
  );
}
