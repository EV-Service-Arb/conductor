import { toast } from "@evinvest/uikit";
import { createElement } from "react";

import { Refused, SA_BALANCE_SHORT } from "@/shared/api";
import type { T } from "@/shared/i18n";

import { failureText } from "./failure-text";
import { FundOffer } from "./fund";
import { MandateOffer } from "./mandate";
import { state } from "@/shared/i18n";

/** A failed write, told as a toast; a 401 has already sent the browser to sign in. */
export function notifyFailure(e: unknown, t: T): void {
  if (e instanceof Refused) {
    if (e.failure.code === "unaffordable") toast.error(failureText(e.failure, t), { description: createElement(MandateOffer) });
    else if (e.failure.code === SA_BALANCE_SHORT) toast.error(failureText(e.failure, t), { description: createElement(FundOffer) });
    else if (e.failure.code !== "unauthenticated") toast.error(failureText(e.failure, t));
    return;
  }
  toast.error(t(state.error, "Could not load this. {detail}", { detail: e instanceof Error ? e.message : String(e) }));
}
