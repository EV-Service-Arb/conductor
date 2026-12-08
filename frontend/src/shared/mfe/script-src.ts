// The pages' only script sinks are the bundle loaders here; which hosts they may load from is the
// policy's script-src (crates/server/src/web.rs), so the policy passes a URL as it is.
declare const trustedTypes: { createPolicy(name: string, rules: { createScriptURL(url: string): string }): { createScriptURL(url: string): string } } | undefined;

const policy = typeof trustedTypes === "undefined" ? null : trustedTypes.createPolicy("panel-mfe", { createScriptURL: (url) => url });

/** `url` as `script.src` takes it under Trusted Types. */
export function scriptSrc(url: string): string {
  return policy ? policy.createScriptURL(url) : url;
}
