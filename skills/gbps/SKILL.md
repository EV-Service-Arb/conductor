---
name: gbps
description: Service-Arb's gmails and Google Business Profiles (GBP, GMB) — adding, creating, verifying, states and moves, suspension, Google's mail and support cases, review replies, brands, logos, photos, documents (Kbis, bills), the review kit and QR, antidetect browsers and cloud phones, the trash. Use for "my GBPs", "add a GBP", "verify", "reply to Google", "reply to a review", "start the browser".
---

# GBPs

A gmail is a managing gmail; its GBPs sit on it. Each GBP has a state, and `next`, the moves open from it.
`gmails` lists every gmail with its GBPs, the start of most tasks. Shared rules: the `service-arb` skill.

## Adding

- On Google already: `resolve_place` (or `suggest_places` as one types) finds the place, `add_gmb` adds it.
  Both buy Places requests.
- Not on Google: `create_gmb`, a draft by its candidate spots (`set_spots`), or one verifying or suspended by a
  location.
- From the gmail's own Business Profile list: `pull_gmbs`, through the gmail's browser.
- A trade: `set_gmb_trades`; a brand: `set_brands`.

## State

- `move_gmb` moves it; only a move in its `next` is taken.
- `sync_gmb` overwrites a verified GBP with what Google shows now (Places).
- `gmb_log`: what changed and what was done, `gmb_mail`: every try to verify it and its mail.
- `edit_gmb`, `place_gmb`, `set_gmb_country` correct what Google does not hold.

## Mail with Google

Google's mail about a GBP is followed into cases (`mail_cases`, `mail_case`): whose turn it is, and why.

- `draft_mail` writes a reply with a model (spends); `edit_mail_draft` keeps the person's edit.
- `send_mail_draft` sends it to Google from the case's gmail, once (send).
- `give_mail`: what the case asks of the person is given. `mail_stats`: what was asked of Google and its answers.
- `set_mail_auto`, `set_mail_settings`: replies written and sent by themselves, each charged.

## Review replies

`review_replies` lists the drafted replies and the price of another; `draft_review_reply` writes one (spends),
`edit_review_reply` rewrites it. Nothing goes to Google: the owner posts it by hand.

## Brands, documents, the kit

- `brands`, `add_brand` (under a gmail and a category), `set_logo`, `add_photo`, `label_photo`.
- `documents`, `add_document`: what was given for a GBP, kept for Google's next ask and an appeal.
- The review kit: a category's drafts (`kit_pool`, `add_kit_draft`), a GBP's QR (`gmb_kit`, `set_gmb_kit`,
  a Places lookup), kits over several GBPs and their tally (`kits`, `put_kit`, `kit`).

## Browsers

Each gmail can have an antidetect browser or a cloud phone (`gmail_connections`, `set_browser`).
`start_browser` bills browser or phone minutes while it runs: `stop_browser` when done. `open_thread` opens a
thread in it, on the gmail's Google session.

## Removing

`remove_gmb`, `remove_gmail` move to the trash (`trash`, `restore_gmb`, `restore_gmail`);
`erase_gmb`, `erase_gmail` delete for good.
