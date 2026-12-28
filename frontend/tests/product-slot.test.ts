import { ACCOUNT_TAG } from "@evinvest/concierge";
import { beforeEach, describe, expect, it, vi } from "vitest";

// run outside React over the fake store: not under a `use` name, which the lint reads as a render
import { useProductSlot as productSlot } from "@/views/account/ui/use-product-slot";

// The suite has no DOM: the hook runs over a store of its states and its one effect, on a fake wrapper.
const hooks = vi.hoisted(() => ({
  states: [] as unknown[],
  next: 0,
  effect: undefined as undefined | { deps: unknown[]; cleanup: (() => void) | void },
  pending: undefined as undefined | (() => void),
}));

vi.mock("react", async (actual) => ({
  ...(await actual<object>()),
  useState: (initial: unknown) => {
    const at = hooks.next++;
    if (at === hooks.states.length) hooks.states.push(initial);
    const set = (value: unknown) => {
      hooks.states[at] = typeof value === "function" ? (value as (was: unknown) => unknown)(hooks.states[at]) : value;
    };
    return [hooks.states[at], set];
  },
  useEffect: (run: () => (() => void) | void, deps: unknown[]) => {
    if (hooks.effect !== undefined && deps.every((d, i) => d === hooks.effect!.deps[i])) return;
    hooks.pending = () => {
      hooks.effect?.cleanup?.();
      hooks.effect = { deps, cleanup: run() };
    };
  },
}));

class FakeElement {
  isConnected = true;
  private attributes = new Map<string, string>();
  getAttribute = (name: string) => this.attributes.get(name) ?? null;
  setAttribute = (name: string, value: string) => void this.attributes.set(name, value);
  removeAttribute = (name: string) => void this.attributes.delete(name);
}

let mutated: () => void;
class Wrapper extends EventTarget {
  element: FakeElement | null = new FakeElement();
  querySelector = (selector: string) => (selector === ACCOUNT_TAG ? this.element : null);
}

let wrapper: Wrapper;
let scope: string | null;

function render() {
  hooks.next = 0;
  const shown = productSlot(scope);
  const effect = hooks.pending;
  hooks.pending = undefined;
  effect?.();
  return shown;
}

const slot = () => render().slot;
const fire = (detail: unknown) => wrapper.dispatchEvent(new CustomEvent("ev:product-section", { detail }));
const named = () => wrapper.element!.getAttribute("data-product-scope");
const node = () => new FakeElement() as unknown as HTMLElement;

beforeEach(() => {
  Object.assign(hooks, { states: [], effect: undefined, pending: undefined });
  vi.stubGlobal("HTMLElement", FakeElement);
  vi.stubGlobal(
    "MutationObserver",
    class {
      constructor(callback: () => void) {
        mutated = callback;
      }
      observe() {}
      disconnect() {}
    },
  );
  wrapper = new Wrapper();
  scope = "sa";
  render().attach(wrapper as unknown as HTMLDivElement);
  render();
});

describe("the account element's slot", () => {
  it("names its scope on the element and hands over the node of its own section", () => {
    const container = node();
    expect(named()).toBe("sa");
    fire({ scope: "sa", container });
    expect(slot()).toBe(container);
  });

  it.each([
    ["another scope", { scope: "invest", container: null }],
    ["no scope", { container: null }],
    ["no container", { scope: "sa" }],
    ["no detail", null],
    ["a string detail", "sa"],
  ])("keeps its node on an event with %s", (_what, detail) => {
    const container = node();
    fire({ scope: "sa", container });
    fire(detail);
    expect(slot()).toBe(container);
  });

  it("is empty after container: null", () => {
    fire({ scope: "sa", container: node() });
    fire({ scope: "sa", container: null });
    expect(slot()).toBeNull();
  });

  it("is empty after the element with its node is removed, with no event heard", () => {
    const container = node() as unknown as FakeElement;
    fire({ scope: "sa", container });
    wrapper.element = null;
    container.isConnected = false;
    mutated();
    expect(slot()).toBeNull();
  });

  it("names its scope again on a remounted element", () => {
    wrapper.element = new FakeElement();
    mutated();
    expect(named()).toBe("sa");
  });

  it("asks for nothing and lets go of its node once the scope is null", () => {
    fire({ scope: "sa", container: node() });
    scope = null;
    render();
    expect(named()).toBeNull();
    expect(slot()).toBeNull();
    fire({ scope: "sa", container: node() });
    expect(slot()).toBeNull();
  });
});
