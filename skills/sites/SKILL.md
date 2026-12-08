---
name: sites
description: Service-Arb's sites — the landings' leads (calls, stages, bookings, payments), places and their live settings, pricing and price previews, experiments, the funnel, bookings, invoices. Use for "leads", "overdue leads", "call back", "funnel", "pricing", "price list", "experiment", "booking", "invoice".
---

# Sites

The sites' business: the leads the landings bring in, the places they serve, and what they charge. Its operations
are `sites_<id>`; each needs a `sa:sites:*` grant, its `x-permission`, which `request_access` asks for. None
spends tokens. Shared rules: the `service-arb` skill.

- **Leads**: `sites_lead_counts` (by stage, and overdue for a first contact), `sites_list_leads`, `sites_get_lead`
  (the lead and its events). Working one: `sites_attempt_call` then `sites_call_outcome`, `sites_no_answer`,
  `sites_mark_messaged`, `sites_move_lead` (contacted, quoted, won, lost, completed), `sites_book_lead`,
  `sites_close_booking`, `sites_record_payment`. `sites_create_lead` adds one by hand.
- **Places**: `sites_list_places`, `sites_gmbs` (each GBP's places and their recent leads),
  `sites_place_settings`, `sites_set_place_settings` (whole; the sites take them on their next read),
  `sites_place_history`, `sites_revert_place_settings`, `sites_withdraw_place`, `sites_restore_place`,
  `sites_link_gmb`.
- **Pricing**: `sites_list_pricing`, `sites_get_pricing`, `sites_preview_price` (a model, saved or not, on
  answers), `sites_set_pricing`, `sites_pricing_changes`, `sites_set_locales`.
- **Analysis**: `sites_funnel`, `sites_list_experiments`, `sites_configure_experiment`.
- **Bookings**: `sites_unmatched_bookings`, `sites_attach_booking`; a brand's calendar through
  `sites_google_consent`.
- **Invoices**: `sites_list_invoices`, `sites_get_invoice`, `sites_create_invoice` (issued with a pay page).
