import { toast } from "@evinvest/uikit";
import { createElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { held } from "@/entities/tokens/model/usd";
import { Refused } from "@/shared/api";
import type { Tokens } from "@/shared/api/schema";
import type { T } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

vi.mock("@evinvest/uikit", async (actual) => ({ ...(await actual<object>()), toast: { error: vi.fn() } }));
vi.mock("@/shared/i18n", async (actual) => ({ ...(await actual<object>()), useT: () => (_key: unknown, text: string) => text }));
vi.mock("@/shared/lib/location", () => ({
  ViewLink: ({ to, children }: { to: { view: string }; children?: ReactNode }) => createElement("a", { href: `/${to.view}` }, children),
}));

const t = ((_key: unknown, text: string) => text) as unknown as T;
const offered = () => {
  const [message, options] = vi.mocked(toast.error).mock.lastCall!;
  // by component name, not by import: the file must load, and fail on its assertions, without `fund.tsx`
  return { message, offer: ((options?.description as ReactElement | undefined)?.type as { name: string } | undefined)?.name };
};

beforeEach(() => {
  vi.mocked(toast.error).mockClear();
});

describe("notifyFailure on a refused spend", () => {
  it("offers to move money on sa_balance_short", () => {
    notifyFailure(new Refused({ code: "sa_balance_short", error: "SA account is short" }), t);
    expect(offered()).toEqual({ message: "SA account is short", offer: "FundOffer" });
  });

  it("offers the mandate on unaffordable", () => {
    notifyFailure(new Refused({ code: "unaffordable", error: "over the cap" }), t);
    expect(offered()).toEqual({ message: "over the cap", offer: "MandateOffer" });
  });

  it("says nothing on unauthenticated", () => {
    notifyFailure(new Refused({ code: "unauthenticated", error: "sign in" }), t);
    expect(toast.error).not.toHaveBeenCalled();
  });
});

describe("the fund offer", () => {
  it("links to the wallet page as 'Move money to your SA account'", async () => {
    const fund = "@/shared/ui/fund";
    const { FundOffer } = (await import(/* @vite-ignore */ fund)) as typeof import("@/shared/ui/fund");
    const html = renderToStaticMarkup(createElement(FundOffer));
    expect(html).toContain('href="/wallet"');
    expect(html).toContain("Move money to your SA account</a>");
  });
});

describe("what a person can spend from", () => {
  const tokens = (wallet: Tokens["wallet"]) => ({ credits: 2_000_000, wallet }) as Tokens;

  it("is credits plus the SA account, never the main balance", () => {
    expect(held(tokens({ state: "linked", allocated: 3_000_000, main: 50_000_000 }))).toBe(5_000_000);
  });

  it.each<Tokens["wallet"]>([{ state: "unlinked" }, { state: "off" }, { state: "down", why: "timeout" }])("is credits alone when the wallet is $state", (wallet) => {
    expect(held(tokens(wallet))).toBe(2_000_000);
  });
});
