"use client";

import { ACCOUNT_TAG } from "@evinvest/concierge";
import { useEffect, useState } from "react";

// Concierge 0.7.0's contract, spelled here: the SDK installed predates it. An element
// that does not know the attribute never fires the event, and the slot stays empty.
const SCOPE_ATTRIBUTE = "data-product-scope";
const SECTION_EVENT = "ev:product-section";

/** `ev:product-section`'s node for `scope`; undefined for a detail that is not about it. */
function containerOf(event: Event, scope: string): HTMLElement | null | undefined {
  const detail: unknown = event instanceof CustomEvent ? event.detail : null;
  if (typeof detail !== "object" || detail === null || !("scope" in detail) || detail.scope !== scope || !("container" in detail)) return undefined;
  return detail.container instanceof HTMLElement ? detail.container : null;
}

/**
 * The node the account element inside `wrapper` hands over for `scope`'s own section, to
 * render into with a portal; `scope` null asks for none.
 */
export function useProductSlot(scope: string | null) {
  const [wrapper, attach] = useState<HTMLDivElement | null>(null);
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  useEffect(() => {
    if (wrapper === null || scope === null) return;
    const hear = (event: Event) => {
      const container = containerOf(event, scope);
      if (container !== undefined) setSlot(container);
    };
    wrapper.addEventListener(SECTION_EVENT, hear);
    // the SDK's wrapper creates the element itself, once its bundle is in, and anew on a new `key`
    const name = () => {
      const element = wrapper.querySelector(ACCOUNT_TAG);
      if (element !== null && element.getAttribute(SCOPE_ATTRIBUTE) !== scope) element.setAttribute(SCOPE_ATTRIBUTE, scope);
      // a removed element's `container: null` is fired detached and never gets here
      setSlot((now) => (now?.isConnected ? now : null));
    };
    name();
    const observer = new MutationObserver(name);
    observer.observe(wrapper, { childList: true, subtree: true });
    return () => {
      observer.disconnect();
      wrapper.removeEventListener(SECTION_EVENT, hear);
      wrapper.querySelector(ACCOUNT_TAG)?.removeAttribute(SCOPE_ATTRIBUTE);
      setSlot(null);
    };
  }, [wrapper, scope]);
  return { attach, slot };
}
