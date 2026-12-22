import { type T, account } from "@/shared/i18n";

/** How far a key or a connected app acts before a person agrees. */
export const LEVELS: [string, (t: T) => string][] = [
  ["ask", (t) => t(account.connections.ask, "Ask me first")],
  ["spend", (t) => t(account.connections.spend, "Spend on its own")],
  ["act", (t) => t(account.connections.act, "Act on its own")],
];
