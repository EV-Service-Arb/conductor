---
name: sites
description: Service-Arb's sites — the landings' leads (calls, stages, bookings, payments), places and their live settings, pricing and price previews, experiments, the funnel, bookings, invoices. Use for "leads", "overdue leads", "call back", "funnel", "pricing", "price list", "experiment", "booking", "invoice".
---

# Sites

The sites' business: the leads the landings bring in, the places they serve, and what they charge. Its operations
are `sites.<id>`; each needs a `sa:sites:*` grant, its `x-permission`, which `request_access` asks for. None
spends tokens. Shared rules: the `service-arb` skill.

- **Leads**: `sites.lead_counts` (by stage, and overdue for a first contact), `sites.list_leads`, `sites.get_lead`
  (the lead and its events). Working one: `sites.attempt_call` then `sites.call_outcome`, `sites.no_answer`,
  `sites.mark_messaged`, `sites.move_lead` (contacted, quoted, won, lost, completed), `sites.book_lead`,
  `sites.close_booking`, `sites.record_payment`. `sites.create_lead` adds one by hand.
- **Places**: `sites.list_places`, `sites.gmbs` (each GBP's places and their recent leads),
  `sites.place_settings`, `sites.set_place_settings` (whole; the sites take them on their next read),
  `sites.place_history`, `sites.revert_place_settings`, `sites.withdraw_place`, `sites.restore_place`,
  `sites.link_gmb`.
- **Pricing**: `sites.list_pricing`, `sites.get_pricing`, `sites.preview_price` (a model, saved or not, on
  answers), `sites.set_pricing`, `sites.pricing_changes`, `sites.set_locales`.
- **Analysis**: `sites.funnel`, `sites.list_experiments`, `sites.configure_experiment`.
- **Bookings**: `sites.unmatched_bookings`, `sites.attach_booking`; a brand's calendar through
  `sites.google_consent`.
- **Invoices**: `sites.list_invoices`, `sites.get_invoice`, `sites.create_invoice` (issued with a pay page).
