// The host side of banking's wallet bundle (banking, wallet/frontend/mfe/wallet/entry.tsx; the
// contract is banking docs/WALLET-INTENTS.md). Names must stay in step.

/** The one origin that may carry out a money action and report its result. */
export const WALLET_ORIGIN = "https://evinvest.ltd";

/**
 * Where banking publishes the bundle (`/mfe/banking/wallet.js`, as its registry.json says).
 * Not served by the panel on purpose: the elements talk to the origin they were loaded from
 * (balances, history, action pages), so a copy under the panel's origin would ask the panel for
 * `/api/wallet`.
 */
export const WALLET_SCRIPT = `${WALLET_ORIGIN}/mfe/banking/wallet.js`;

/**
 * The bytes of `WALLET_SCRIPT` this panel runs (docs/spec/wallet.md: its money forms run in this
 * page), as SRI. `.github/workflows/wallet-pin.yml` repins it by PR
 * from banking's source, never from what evinvest.ltd serves: its latest release and its main,
 * space-separated, so the next bundle is accepted before banking rolls it out (banking#601).
 */
// r[impl wallet.pinned]
export const WALLET_SCRIPT_INTEGRITY = "sha256-5eePeEb/tZl8ufCWnivAtXUdlDawy/1e7d7hXjTFEgQ=";

/** The lowest `static apiVersion` of the bundle's elements that speaks this contract (3: `actions="inline"`). */
export const WALLET_API_VERSION = 3;

/** The scope host id the elements show (main plus this scope's compartments). */
export const WALLET_SCOPE = "sa";
