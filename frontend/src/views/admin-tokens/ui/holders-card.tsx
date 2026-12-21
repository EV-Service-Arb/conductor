"use client";

import { Button, Card, CardContent, InputGroup, InputGroupAddon, InputGroupInput, Table, TableBody, TableCell, TableHead, TableHeader, TableRow, cn } from "@evinvest/uikit";
import { ArrowDown, ArrowUp, ArrowUpDown, Search } from "lucide-react";
import { type ReactNode, useState } from "react";

import { tokens, usd } from "@/entities/tokens";
import type { TokenHolder } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { age } from "@/shared/lib/time";
import { useButtonSize } from "@/shared/ui/touch";

type Key = "person" | "balance" | "spent" | "age";
type Sort = { key: Key; desc: boolean };

const label = (h: TokenHolder) => h.name || h.email;
const COMPARE: Record<Key, (a: TokenHolder, b: TokenHolder) => number> = {
  person: (a, b) => label(a).localeCompare(label(b)),
  balance: (a, b) => a.balance - b.balance,
  spent: (a, b) => a.spent - b.spent,
  age: (a, b) => Date.parse(b.first_seen) - Date.parse(a.first_seen), // ascending: the newest first
};

/** Everyone's balance, searched by name or email, sorted by any column. */
export function HoldersCard({ holders, onChange }: { holders: TokenHolder[]; onChange: (h: TokenHolder) => void }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<Sort>({ key: "person", desc: false });

  const q = query.trim().toLowerCase();
  const rows = holders.filter((h) => h.name.toLowerCase().includes(q) || h.email.toLowerCase().includes(q)).sort((a, b) => (sort.desc ? -1 : 1) * COMPARE[sort.key](a, b));

  const head = (key: Key, children: ReactNode, right?: boolean) => {
    const on = sort.key === key;
    const Icon = !on ? ArrowUpDown : sort.desc ? ArrowDown : ArrowUp;
    return (
      <TableHead align={right ? "end" : "start"} aria-sort={on ? (sort.desc ? "descending" : "ascending") : "none"}>
        <button type="button" className={cn("inline-flex items-center gap-1 uppercase hover:text-ink", on && "text-ink")} onClick={() => setSort({ key, desc: on ? !sort.desc : key === "balance" || key === "spent" })}>
          {children}
          <Icon aria-hidden className={cn("size-3", !on && "opacity-40")} />
        </button>
      </TableHead>
    );
  };

  return (
    <Card className="h-full gap-0 overflow-hidden py-0">
      <div className="border-b border-border p-3">
        <InputGroup>
          <InputGroupAddon>
            <Search aria-hidden />
          </InputGroupAddon>
          <InputGroupInput type="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t(tokens.admin.search, "Name or email")} aria-label={t(tokens.admin.search, "Name or email")} />
        </InputGroup>
      </div>
      {/* the kit's container is the table's scroller, so the head sticks in it */}
      <CardContent className="min-h-0 flex-1 p-0 [&_[data-slot=table-container]]:h-full [&_[data-slot=table-container]]:overflow-y-auto">
        <Table variant="card">
          <TableHeader className="sticky top-0 z-10 bg-card">
            <TableRow>
              {head("person", t(tokens.admin.user, "Person"))}
              {head("balance", t(tokens.admin.balance, "Credits"), true)}
              {head("spent", t(tokens.admin.spent, "Spent"), true)}
              {head("age", t(tokens.admin.age, "Age"), true)}
              <TableHead>
                <span className="sr-only">{t(tokens.admin.change, "Change")}</span>
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.map((h) => (
              <TableRow key={h.user_id}>
                <TableCell>
                  <span className="text-ink">{label(h)}</span>
                  {h.name && <span className="ml-2 text-ink-soft">{h.email}</span>}
                </TableCell>
                <TableCell align="end" className="tabular-nums">{usd(h.balance)}</TableCell>
                <TableCell align="end" className="tabular-nums">{usd(h.spent)}</TableCell>
                <TableCell align="end" className="text-ink-soft" title={h.first_seen}>
                  {age(h.first_seen, locale)}
                </TableCell>
                <TableCell align="end">
                  <Button variant="ghost" size={button("sm")} onClick={() => onChange(h)}>
                    {t(tokens.admin.change, "Change")}
                  </Button>
                </TableCell>
              </TableRow>
            ))}
            {rows.length === 0 && (
              <TableRow className="hover:bg-transparent">
                <TableCell colSpan={5} className="text-center text-ink-soft">
                  {t(tokens.admin.noMatch, "Nobody matches.")}
                </TableCell>
              </TableRow>
            )}
          </TableBody>
        </Table>
      </CardContent>
    </Card>
  );
}
