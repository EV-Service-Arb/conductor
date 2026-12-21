import type { Tokens } from "@/shared/api/schema";

/** Millionths of a dollar as sa_core's `Usd` writes them: cents, and under a dollar the rest of a sub-cent amount (`$12.30` of 12.304, `$0.0017`). */
export function usd(micros: number): string {
  if (!Number.isSafeInteger(micros)) throw new Error(`${micros} is no count of millionths of a dollar`);
  const n = Math.abs(micros);
  const digits = String(n % 1_000_000).padStart(6, "0");
  const kept = digits.replace(/0+$/, "");
  const whole = Math.floor(n / 1_000_000);
  return `${micros < 0 ? "-" : ""}$${whole}.${whole > 0 || kept.length <= 2 ? digits.slice(0, 2) : kept}`;
}

/** Dollars typed, in millionths; `undefined` when it is no amount of 0 or more. */
export function micros(dollars: string): number | undefined {
  const n = dollars.trim() === "" ? NaN : Number(dollars);
  return Number.isFinite(n) && n >= 0 ? Math.round(n * 1e6) : undefined;
}

/** What the caller holds: credits, and on a linked wallet what is allocated to SA and their main. */
export function held({ credits, wallet }: Tokens): number {
  // `main` null: their mandate lets a spill take none of it
  return credits + (wallet.state === "linked" ? wallet.allocated + (wallet.main ?? 0) : 0);
}
