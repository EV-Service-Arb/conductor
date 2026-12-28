import { beforeEach, describe, expect, it, vi } from "vitest";

import openapi from "@/shared/api/openapi.json";

// Node takes no relative URL; the client reads `Request` once, when it is created.
vi.hoisted(() => {
  const Real = globalThis.Request;
  globalThis.Request = class extends Real {
    constructor(input: RequestInfo | URL, init?: RequestInit) {
      super(typeof input === "string" ? new URL(input, "http://panel.test") : input, init);
    }
  };
});

import { api, ok, Refused } from "@/shared/api";

const answer = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const refusal = (code: string) => ({ code, error: `refused as ${code}` });
const add = () => api.POST("/gmails/{id}/gmbs", { params: { path: { id: 1 } }, body: { place_id: "p", state: "verified" } });

beforeEach(() => {
  vi.stubGlobal("document", { cookie: "sa_csrf=token" });
});

describe("the generated client on a short SA account", () => {
  it("returns sa_balance_short from adding a GBP as a refusal value", async () => {
    vi.stubGlobal("fetch", async () => answer(402, refusal("sa_balance_short")));
    await expect(add()).resolves.toMatchObject({ error: { code: "sa_balance_short", error: "refused as sa_balance_short" } });
  });

  it("returns sa_balance_short from pulling a placement study as a refusal value", async () => {
    vi.stubGlobal("fetch", async () => answer(402, refusal("sa_balance_short")));
    const pulled = api.POST("/placement/studies/{sha}/pull", { params: { path: { sha: "abc" }, query: { depth: 20, via: "places" } } });
    await expect(pulled).resolves.toMatchObject({ error: { code: "sa_balance_short" } });
  });

  it("throws it from ok() as Refused with the code", async () => {
    vi.stubGlobal("fetch", async () => answer(402, refusal("sa_balance_short")));
    const thrown = await ok(add()).catch((e: unknown) => e);
    expect(thrown).toBeInstanceOf(Refused);
    expect((thrown as Refused).failure.code).toBe("sa_balance_short");
  });

  // The stale-client guard: a document generated before the code existed lists `unaffordable` without it.
  it("lists sa_balance_short on every operation that can refuse a spend", () => {
    const operations = Object.entries(openapi.paths as Record<string, Record<string, { "x-errors"?: Record<string, number> }>>).flatMap(([path, item]) =>
      Object.entries(item).map(([method, op]) => ({ at: `${method.toUpperCase()} ${path}`, errors: op["x-errors"] ?? {} })),
    );
    const spending = operations.filter(({ errors }) => errors.unaffordable !== undefined);
    expect(spending.map(({ at }) => at)).toEqual(expect.arrayContaining(["POST /gmails/{id}/gmbs", "POST /gmbs/localfalcon/read"]));
    expect(spending.filter(({ errors }) => errors.sa_balance_short !== 402).map(({ at }) => at)).toEqual([]);
  });
});
