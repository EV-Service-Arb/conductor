import { Button, Checkbox, toast } from "@evinvest/uikit";
import { isValidElement, type ReactElement, type ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { AttachFiles } from "@/entities/gmb";
import { GmailSelect } from "@/features/add-gmb/ui/gmail-select";
import { LocalFalconImport } from "@/features/add-gmb/ui/localfalcon-import";

// The suite has no DOM. The component is called as a function over the hook store below, and is driven
// by the props it hands its children; the API client and the refusal handling are the real ones.
const hooks = vi.hoisted(() => {
  const Real = globalThis.Request;
  globalThis.Request = class extends Real {
    constructor(input: RequestInfo | URL, init?: RequestInit) {
      super(typeof input === "string" ? new URL(input, "http://panel.test") : input, init);
    }
  };
  return { states: [] as unknown[], next: 0, adding: undefined as Promise<void> | undefined };
});

vi.mock("react", async (actual) => ({
  ...(await actual<object>()),
  useId: () => "id",
  useState: (initial: unknown) => {
    const at = hooks.next++;
    if (at === hooks.states.length) hooks.states.push(initial);
    const set = (value: unknown) => {
      hooks.states[at] = typeof value === "function" ? (value as (was: unknown) => unknown)(hooks.states[at]) : value;
    };
    return [hooks.states[at], set];
  },
}));
vi.mock("@evinvest/uikit", async (actual) => ({ ...(await actual<object>()), toast: { error: vi.fn() } }));
vi.mock("@/shared/i18n", async (actual) => ({ ...(await actual<object>()), useT: () => (_key: unknown, text: string) => text }));
vi.mock("@/shared/ui/touch", () => ({ useButtonSize: () => () => "md" }));
vi.mock("@/entities/gmb", () => ({ AttachFiles: () => null, useGmails: () => ({ status: "loading", reload: () => {} }) }));
vi.mock("@/features/add-gmb/ui/gmail-select", () => ({ GmailSelect: () => null }));
vi.mock("@/entities/tokens", () => ({
  usd: String,
  useTokens: () => ({ status: "ok", data: { prices: { "places.details": 17_000 } } }),
  useSpendConfirm: () => ({
    ask: (_cost: number, act: () => Promise<void>) => {
      hooks.adding = act();
    },
    dialog: null,
  }),
}));

type Props = Record<string, unknown> & { children?: ReactNode };

function elements(node: ReactNode): ReactElement<Props>[] {
  if (Array.isArray(node)) return node.flatMap(elements);
  if (!isValidElement<Props>(node)) return [];
  return [node, ...elements(node.props.children)];
}

function render() {
  hooks.next = 0;
  return elements(LocalFalconImport({ onClose: () => {} }));
}

const find = (type: unknown) => {
  const found = render().find((e) => e.type === type);
  if (found === undefined) throw new Error("the element is not shown");
  return found.props;
};

const answer = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const PLACES = ["first", "second", "third"];
let added: string[];

/** Reads a file of three new places, ticks them all and presses Add; each add is refused with the next of `codes`. */
async function importRefused(...codes: [string, number][]) {
  vi.stubGlobal("fetch", async (request: Request) => {
    if (request.url.endsWith("/gmbs/localfalcon/read"))
      return answer(200, { rows: PLACES.map((place_id) => ({ place_id, name: place_id, address: null, landing: { as: "new" } })) });
    const { place_id } = (await request.json()) as { place_id: string };
    const [code, status] = codes[added.length] ?? codes.at(-1)!;
    added.push(place_id);
    return answer(status, { code, error: `refused as ${code}` });
  });
  (find(AttachFiles).onFiles as (files: unknown[]) => void)([{ text: async () => "first\nsecond\nthird" }]);
  await vi.waitFor(() => expect(render().some((e) => e.type === Checkbox)).toBe(true));
  (find(Checkbox).onCheckedChange as (v: boolean) => void)(true);
  (find(GmailSelect).onPick as (id: number) => void)(1);
  (find(Button).onClick as () => void)();
  await hooks.adding;
}

// by component name, not by import: the file must load, and fail on its assertions, without `fund.tsx`
const offersFunds = () => render().some((e) => typeof e.type === "function" && e.type.name === "FundOffer");

beforeEach(() => {
  hooks.states = [];
  hooks.adding = undefined;
  added = [];
  vi.mocked(toast.error).mockClear();
  vi.stubGlobal("document", { cookie: "sa_csrf=token" });
});

describe("a LocalFalcon import", () => {
  it("posts no further place after sa_balance_short and offers to move money", async () => {
    await importRefused(["sa_balance_short", 402]);
    expect(added).toEqual(["first"]);
    expect(offersFunds()).toBe(true);
  });

  it("posts no further place after unaffordable and offers no money move", async () => {
    await importRefused(["unaffordable", 402]);
    expect(added).toEqual(["first"]);
    expect(offersFunds()).toBe(false);
  });

  it("goes on past a refusal of one place and stops at the first one short of funds", async () => {
    await importRefused(["conflict", 409], ["sa_balance_short", 402]);
    expect(added).toEqual(["first", "second"]);
    expect(offersFunds()).toBe(true);
  });

  it("tries every place when each is refused for its own sake", async () => {
    await importRefused(["conflict", 409]);
    expect(added).toEqual(PLACES);
    expect(offersFunds()).toBe(false);
  });
});
