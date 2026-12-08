import { port, root, stackConfig } from "./playwright.config";

// The static export prod serves (`dev --fixed`), built once from a copy of the checkout: what `next dev` hides.
const panel = port("E2E_FIXED_STACK_PORT");
export default stackConfig({
  stack: {
    argv: ["--port", String(panel), "--fixed", "--role", "admin", "--no-peers"],
    env: { SA_CONDUCTOR_CONFIG: new URL("./conductor.nix", import.meta.url).pathname },
    state: `${root}result/port-${panel}`,
    web: `http://localhost:${panel}`,
    health: `http://127.0.0.1:${panel}/health`,
    fresh: "fixed",
  },
  specs: { testMatch: "*.fixed.spec.ts" },
});
