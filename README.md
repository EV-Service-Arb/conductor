# Service-Arb

Service-Arb runs Google Business Profiles (GBPs) in a trade and a city, and passes the work they bring in to
tradespeople it subcontracts. This plugin lets Claude work the Service-Arb account at
[sa.evinvest.ltd](https://sa.evinvest.ltd): the gmails and GBPs, their states and their mail with Google, replies
to reviews, studies of where demand sits and how contested it is, the sites' leads, places and pricing, the
review archive, and the playbook, a knowledge base on the trade where every claim links its dated source.

## Connect

Add the plugin and press **Connect** on its `service-arb` connector. Sign in with Google, then pick on one page how
far Claude acts on its own:

- **Ask me first** (the default): whatever deletes, sends or spends waits for you: Claude asks, or the call waits in
  your alerts (the panel's bell, Telegram) until you run it ([how](https://sa.evinvest.ltd/connect#held))
- **Spend on its own**
- **Act on its own**

Any Google account signs in. It holds a starting token balance, renewed daily, and sees the operations its
permissions open; the sites' operations need a grant, asked for at [sa.evinvest.ltd/access](https://sa.evinvest.ltd/access).
The connection stays until you revoke it on your account page at [sa.evinvest.ltd](https://sa.evinvest.ltd);
signing out of the web panel does not end it.

## Tokens

A token is worth $0.001: 1000 tokens are $1. Google Places requests, model answers, browser and cloud phone
minutes and studies' searches are bought with tokens. What something costs is quoted before it is bought, and
nothing is bought past the balance.

## What it contains and sends

- `.mcp.json`: one remote MCP server, `https://sa.evinvest.ltd/mcp`, signed in to over OAuth. Everything the
  plugin does goes through it, as the signed-in account
- `skills/`: instructions for Claude on running Service-Arb's operations, in plain text

The plugin runs nothing on your machine: no hooks, scripts or local servers. What you ask Claude to do is sent to
sa.evinvest.ltd. Some operations reach outside on your instruction: mail to Google support from your managing
gmail, a test message to a webhook, Slack, Discord or Telegram destination you added.

## Privacy and support

- Privacy policy: [sa.evinvest.ltd/privacy](https://sa.evinvest.ltd/privacy)
- Issues: [github.com/EV-Service-Arb/conductor/issues](https://github.com/EV-Service-Arb/conductor/issues)

Licensed under the [Blue Oak Model License 1.0.0](https://blueoakcouncil.org/license/1.0.0).
