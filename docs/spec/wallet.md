# The wallet in the panel's page

Banking runs its money forms (move, pay, mandate, withdraw) inside the panel's page for each kind its
BFF lists for `https://sa.evinvest.ltd` (banking `docs/WALLET-INTENTS.md`; the model is banking
`docs/WALLET-INPAGE-SPEC.md`, whose control (g) is the panel's). A form's terms and its step-up then
live in the page's JavaScript: any other script there could show other terms than the proof binds.

r[wallet.scripts]

A document of the origin runs no script but the origin's own, its inline ones by hash, and those
below the directories its policy names: no `'unsafe-inline'` in any `script-src` the origin sends,
Grafana's documents included. No page takes markup from a string.

r[wallet.pinned]

`wallet.js` runs only at the bytes its SRI pin names.

# What SA spends

A person's money on banking is their main balance and what of it they moved to their SA account. They
move it either way themselves, on banking; SA moves none.

r[wallet.own_account]

SA spends a person's credits, then what is on their SA account, and never their main balance, whoever
starts the action: the person, a worker, a schedule, a service's walk, an MCP client, the assistant.
The mandate it asks for lets it charge the SA account alone, and it uses no wider right that a mandate
granted earlier gives.

r[wallet.short]

An action that costs more than the credits and the SA account hold is refused before anything is
bought, as `sa_balance_short`: money moved to the SA account is what helps. One refused for another
reason (no mandate, the mandate's caps, banking down) is `unaffordable`. What is charged after the
fact is charged up to what they hold, the rest is SA's loss.

r[wallet.owed]

A charge that banking refuses for now (`insufficient_funds`, `mandate_required`, `mandate_cap`,
`user_frozen`, `scope_frozen`) stays owed. It is taken off what the person can spend, a refusal names it,
and it is sent again under its key, 30 s to 10 min later, until banking charges it. One owed back anyway
(what failed to deliver) and one refused for any other reason is let go.

r[wallet.answers]

An answer on SA's models begins only when the person holds the price of its prompt and its longest answer,
beside what their other answers under way may still cost. What it does not use is free again once it ends.
