// The page's one Trusted Types policy. Script URLs are limited by the CSP's script-src, so what reaches these sinks as
// a string (Turnstile's loader, the placement engine's wasm templates) passes; `createScript` is absent, so eval stays refused.
declare const trustedTypes: { createPolicy(name: string, rules: { createScriptURL(url: string): string; createHTML(html: string): string }): unknown } | undefined;

if (typeof trustedTypes !== "undefined") {
  trustedTypes.createPolicy("default", { createScriptURL: (url) => url, createHTML: (html) => html });
}
