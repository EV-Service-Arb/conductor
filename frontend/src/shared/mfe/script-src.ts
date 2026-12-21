// The pages' only script sinks are the bundle loaders here; which hosts they may load from is the
// CSP's script-src (crates/server/src/web.rs), so the policy only requires a secure URL.
declare const trustedTypes: { createPolicy(name: string, rules: { createScriptURL(url: string): string }): { createScriptURL(url: string): string } } | undefined;

const policy =
  typeof trustedTypes === "undefined"
    ? null
    : trustedTypes.createPolicy("panel-mfe", {
        createScriptURL: (url) => {
          const parsed = new URL(url, location.href);
          if (parsed.origin !== location.origin && parsed.protocol !== "https:") throw new TypeError(`panel-mfe: ${url} is neither this origin nor https`);
          return url;
        },
      });

/** `url` as `script.src` takes it under Trusted Types. */
export function scriptSrc(url: string): string {
  return policy ? policy.createScriptURL(url) : url;
}
