import { toast } from "@evinvest/uikit";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { live, offBy, switched } from "@/features/alert-channels/model/channels";
// the hooks run outside React here, over the fake store: not under a `use` name, which the lint reads as a render
import { useAlertChannels as alertChannels } from "@/features/alert-channels/model/use-alert-channels";
import type { AlertChannels } from "@/shared/api/schema";

// The suite has no DOM: the hook is called as a function over a state store, with the read it gets in the test's hands.
const hooks = vi.hoisted(() => {
  const Real = globalThis.Request;
  globalThis.Request = class extends Real {
    constructor(input: RequestInfo | URL, init?: RequestInit) {
      super(typeof input === "string" ? new URL(input, "http://panel.test") : input, init);
    }
  };
  return { state: null as unknown, read: {} as Record<string, unknown> };
});

vi.mock("react", async (actual) => ({
  ...(await actual<object>()),
  // the hook holds one state
  useState: (initial: unknown) => {
    hooks.state ??= initial;
    return [hooks.state, (value: unknown) => (hooks.state = value)];
  },
}));
vi.mock("@evinvest/api/react", () => ({ useResource: () => hooks.read }));
vi.mock("@evinvest/uikit", async (actual) => ({ ...(await actual<object>()), toast: { error: vi.fn() } }));
vi.mock("@/shared/i18n", async (actual) => ({ ...(await actual<object>()), useT: () => (_key: unknown, text: string) => text }));

const channels = (telegram: boolean, email = true, push = true): AlertChannels => ({
  offered: true,
  channels: [
    { method: "telegram", enabled: telegram, account_enabled: true },
    { method: "email", enabled: email, account_enabled: false },
    { method: "push", enabled: push, account_enabled: true },
  ],
});

const answer = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const read = (data: AlertChannels) => {
  hooks.read = { status: "ok", data, reload };
};
const reload = vi.fn();
let requests: Request[];
let respond: (response: Response) => void;

beforeEach(() => {
  hooks.state = null;
  requests = [];
  reload.mockClear();
  vi.mocked(toast.error).mockClear();
  vi.stubGlobal("document", { cookie: "sa_csrf=token" });
  vi.stubGlobal("fetch", (request: Request) => {
    requests.push(request);
    return new Promise<Response>((resolve) => (respond = resolve));
  });
  read(channels(true));
});

describe("switched()", () => {
  it("changes only the named method, and only its own switch", () => {
    expect(switched(channels(true), "email", false)).toEqual(channels(true, false));
  });
});

describe("live()", () => {
  it.each([
    [true, true, true],
    [true, false, false],
    [false, true, false],
    [false, false, false],
  ])("with enabled %s and account_enabled %s is %s", (enabled, account_enabled, expected) => {
    expect(live({ method: "push", enabled, account_enabled })).toBe(expected);
  });
});

describe("offBy()", () => {
  const push = (enabled: boolean, account_enabled: boolean): AlertChannels => ({ offered: true, channels: [{ method: "push", enabled, account_enabled }] });

  it.each([
    ["a live channel", push(true, true), "push", null],
    ["a method with no switch", push(false, false), "discord", null],
    ["no switches offered", { ...push(false, false), offered: false }, "push", null],
    ["only SA's switch off", push(false, true), "push", "product"],
    ["the account's switch off, SA's on", push(true, false), "push", "account"],
    ["both switches off", push(false, false), "push", "account"],
  ] as const)("with %s is as expected", (_what, all, method, expected) => {
    expect(offBy(all, method)).toBe(expected);
  });
});

describe("a press on a channel switch", () => {
  const press = async () => {
    const done = alertChannels().set("telegram", false);
    await vi.waitFor(() => expect(requests).toHaveLength(1));
    return { done };
  };

  it("shows the expected value at once, then the server's answer", async () => {
    const { done } = await press();
    expect(alertChannels()).toMatchObject({ busy: true, shown: channels(false) });
    expect([requests[0]!.method, new URL(requests[0]!.url).pathname, await requests[0]!.json()]).toEqual(["PUT", "/api/v1/alerts/channels/telegram", { enabled: false }]);
    // the answer differs from the expectation, to tell the two apart
    respond(answer(200, channels(false, true, false)));
    await done;
    expect(alertChannels()).toMatchObject({ busy: false, shown: channels(false, true, false) });
    expect(reload).toHaveBeenCalledOnce();
  });

  it("is taken back and told when refused", async () => {
    const { done } = await press();
    respond(answer(503, { code: "unavailable", error: "the platform does not answer" }));
    await done;
    expect(alertChannels()).toMatchObject({ busy: false, shown: channels(true) });
    expect(toast.error).toHaveBeenCalledWith("the platform does not answer");
    expect(reload).toHaveBeenCalledOnce();
  });

  it("stays shown when a re-read lands during the write", async () => {
    const { done } = await press();
    read(channels(true));
    expect(alertChannels()).toMatchObject({ busy: true, shown: channels(false) });
    respond(answer(200, channels(false)));
    await done;
  });

  it("when refused after an accepted one, undoes only itself", async () => {
    const { done } = await press();
    respond(answer(200, channels(false)));
    await done;
    // the re-read after the accepted press has not landed: the read is still the old one
    const second = alertChannels().set("push", false);
    await vi.waitFor(() => expect(requests).toHaveLength(2));
    respond(answer(503, { code: "unavailable", error: "the platform does not answer" }));
    await second;
    expect(alertChannels()).toMatchObject({ busy: false, shown: channels(false) });
  });

  it("when refused after a re-read landed, gives way to that read", async () => {
    const { done } = await press();
    read(channels(true, true, false));
    respond(answer(503, { code: "unavailable", error: "the platform does not answer" }));
    await done;
    expect(alertChannels()).toMatchObject({ busy: false, shown: channels(true, true, false) });
  });

  it("sends nothing for a second press while one is written", async () => {
    const { done } = await press();
    await alertChannels().set("push", false);
    expect(requests).toHaveLength(1);
    expect(alertChannels().shown).toEqual(channels(false));
    respond(answer(200, channels(false)));
    await done;
  });

  it("gives way to a read that lands after the answer", async () => {
    const { done } = await press();
    respond(answer(200, channels(false)));
    await done;
    read(channels(true, false));
    expect(alertChannels().shown).toEqual(channels(true, false));
  });
});
