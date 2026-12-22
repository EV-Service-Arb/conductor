---
name: service-arb
description: Service-Arb (sa.evinvest.ltd) — Google Business Profiles (GBP, GMB) run in a trade and a city, their work passed to subcontracted tradespeople. Use for "service-arb", "my GBPs", "my gmails", "where should I open", "leads", "tokens", "balance", "what does the playbook say", or any task on the Service-Arb account.
---

# Service-Arb

The account is reached through the `service-arb` server alone. `search` finds an operation and its answer names the
tool that runs it: `read` (only reads, spends nothing), `write` (changes, spends and deletes nothing), `spend`
(buys with tokens), `delete`, `send` (reaches someone outside); some operations are tools of their own
(`playbook_search`). `execute` runs Starlark over the same operations, `poll` follows it: for work of several
calls, such as one operation over every GBP. Without these tools the server is not connected or not signed in: say
so, and stop.

| the question is about | skill |
|---|---|
| what works in the trade, what operators say, verification, suspensions, naming, contractors | `playbook` |
| gmails, GBPs, their states, mail with Google, review replies, brands, documents, the review kit, browsers | `gbps` |
| areas, categories, studies of where demand sits, quotes and pulls, the library | `placement` |
| the sites: leads, places, pricing, experiments, bookings, invoices | `sites` |
| tracked places' reviews: gone, suspended, reinstated; scans | `reviews` |

A question spanning knowledge and the account ("should I appeal this suspension?") takes both: the playbook for
what is known, the account skill for where this GBP stands, each part said to come from which.

## Operations

- `search` with the task's words; the operation ids these skills name are what it lists. A service's operation's id is
  `<service>.<id>` (`sites.list_leads`); one it marks its own tool is that tool too (`playbook_search`).
- Ids and names are the account's, as a read gives them: a GBP id, a gmail, a brand, an area's slug, a lead's
  brand and id. One not at hand is read from its list, never built or guessed.
- An operation `search` does not list is not open to the caller. A 403 names the permission it lacks:
  `request_access` asks the admins for it, and the person waits for the grant.

## Tokens

1000 tokens are $1. An amount is written as tokens with dollars beside: 2400 tokens ($2.40).

Before anything spends, its cost is said, beside the balance (`tokens`): from its quote where it has one
(`quote`, `quote_published_study`), else from the price its read states. Nothing is bought past the balance:
a 402 means the balance does not cover it.

## Proposals

What deletes, sends or spends can wait for the person instead of being done: they chose how far Claude acts on its
own. When asked through the client, say in a line what it does, to what, at what cost, and wait. When it answers
`held` with a `confirmation`, it waits in their alerts (the panel's bell, Telegram): tell them so, and once they say
they ran it, make the same call again with that `confirmation`; it runs once. Running it another way goes around
their choice.

## Answers

Lists are tables, a row per item. Names, ids, states and amounts are given as the account wrote them.
