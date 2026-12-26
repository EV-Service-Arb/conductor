import { toast } from "@evinvest/uikit";
import { beforeEach, describe, expect, it, vi } from "vitest";

// the hooks run outside React here, over the fake store: not under a `use` name, which the lint reads as a render
import { late, live, offBy, switched, unreached, useChannelsState as alertChannels } from "@/entities/alerts";
import type { AlertChannels, Alerts, Cadence, Method } from "@/shared/api/schema";

// The suite has no DOM: the hook is called as a function over a state store, with the read it gets in the test's hands.
const hooks = vi.hoisted(() => {
  const Real = globalThis.Request;
  globalThis.Request = class extends Real {
    constructor(input: RequestInfo | URL, init?: RequestInit) {
      super(typeof input === "string" ? new URL(input, "http://panel.test") : input, init);
    }
  };
  return { state: null as unknown, read: {} as Record<string, unknown>, api: null as unknown };
});

vi.mock("react", async (actual) => ({
  ...(await actual<object>()),
  // the hook holds one state
  useState: (initial: unknown) => {
    hooks.state ??= initial;
    return [hooks.state, (value: unknown) => (hooks.state = value)];
  },
}));
vi.mock("@evinvest/api/react", () => ({
  useResource: (api: unknown) => {
    hooks.api = api;
    return hooks.read;
  },
}));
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

  it("keeps the answer over a read with the old values that landed during the write, until a newer read", async () => {
    const { done } = await press();
    read(channels(true));
    alertChannels(); // the render that read brings, while the write is out
    respond(answer(200, channels(false)));
    await done;
    expect(alertChannels().shown).toEqual(channels(false));
    read(channels(false, true, false));
    expect(alertChannels().shown).toEqual(channels(false, true, false));
  });

  // no render sees these reads before the answer is in: what tells them apart is when each began
  it("ignores a read begun before the accepted press, and follows one begun after it", async () => {
    alertChannels();
    const wrapped = hooks.api as { GET: (path: string, init: object) => Promise<{ data?: AlertChannels }> };
    const fetched = async (values: AlertChannels) => {
      const sent = requests.length;
      const got = wrapped.GET("/alerts/channels", {});
      await vi.waitFor(() => expect(requests).toHaveLength(sent + 1));
      const release = respond;
      return async () => {
        release(answer(200, values));
        return (await got).data!;
      };
    };
    const releaseStale = await fetched(channels(true));
    const done = alertChannels().set("telegram", false);
    await vi.waitFor(() => expect(requests).toHaveLength(2));
    respond(answer(200, channels(false)));
    await done;
    read(await releaseStale());
    expect(alertChannels().shown).toEqual(channels(false));

    const releaseFresh = await fetched(channels(true, true, false));
    read(await releaseFresh());
    expect(alertChannels().shown).toEqual(channels(true, true, false));
  });

  it.each([
    ["an accepted", 200, channels(false)],
    ["a refused", 503, { code: "unavailable", error: "the platform does not answer" }],
  ])("calls onWritten once after %s press", async (_what, status, body) => {
    const onWritten = vi.fn();
    const done = alertChannels(onWritten).set("telegram", false);
    await vi.waitFor(() => expect(requests).toHaveLength(1));
    expect(onWritten).not.toHaveBeenCalled();
    respond(answer(status, body));
    await done;
    expect(onWritten).toHaveBeenCalledOnce();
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

describe("whether an urgent alert reaches the person", () => {
  const to = (method: Method, urgent: Cadence) => ({ id: 1, method, private: true, kind: null, topic_id: null, title: null, cadences: { urgent, important: "off", info: "off" } as const, rules: {}, filter: { gmails: [], trades: [], brands: [], gmbs: [] }, dead: null });
  const alerts = (...destinations: ReturnType<typeof to>[]) => ({ methods: ["telegram", "email", "push", "discord"], destinations }) as unknown as Alerts;
  const switches = (off: Method[], by: "enabled" | "account_enabled" = "enabled"): AlertChannels => ({
    offered: true,
    channels: (["telegram", "email", "push"] as const).map((method) => ({ method, enabled: true, account_enabled: true, ...(off.includes(method) && { [by]: false }) })),
  });
  const both = alerts(to("telegram", "now"), to("push", "hourly"), to("email", "off"));

  it.each(["enabled", "account_enabled"] as const)("is nowhere when every urgent destination is on a channel switched off by %s", (by) => {
    expect(unreached(both, switches(["telegram", "push"], by))).toBe(true);
    expect(late(both, switches(["telegram", "push"], by))).toBe(false);
  });

  it("is somewhere while one of those channels is on", () => {
    expect(unreached(both, switches(["telegram"]))).toBe(false);
  });

  it("is somewhere over a method with no switch", () => {
    expect(unreached(alerts(to("telegram", "now"), to("discord", "now")), switches(["telegram", "email", "push"]))).toBe(false);
  });

  it.each([
    ["not known", null],
    ["not offered", { ...switches(["telegram", "push"]), offered: false }],
  ])("mutes nothing while the switches are %s", (_what, channels) => {
    expect([unreached(both, channels), late(both, channels)]).toEqual([false, false]);
    expect([unreached(alerts(to("push", "hourly")), channels), late(alerts(to("push", "hourly")), channels)]).toEqual([false, true]);
    expect(unreached(alerts(to("telegram", "off")), channels)).toBe(true);
  });

  it("is late when the only Now destination is muted and a live one is Hourly", () => {
    expect(late(both, switches(["telegram"]))).toBe(true);
  });
});
