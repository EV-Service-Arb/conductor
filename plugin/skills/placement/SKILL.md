---
name: placement
description: Service-Arb's placement — where demand for a trade sits in a city and how contested it is — areas, categories and their versions, studies, quotes and pulls of Places searches, the library of published listings and studies. Use for "where should I open", "which city", "study", "pull", "how much would a pull cost", "category", "keywords", "library".
---

# Placement

A study reads an area under a category version: where the category's demand sits across the area's lattice and
how contested it is. Shared rules: the `service-arb` skill.

- **Areas** are everyone's: `areas`, `area`. `put_area` draws one (a city or a circle around a point; Places
  requests), `frame` shows the circle a city would get; `put_step` sets its lattice's step.
- **Categories** are the caller's, a trade in a country, versioned: `categories`, `apply_category` (a new version
  becomes the head; its `head` is the one read off `categories`, or `none` for one not set up, and a stale one is refused 409: read again), `category_history`, `move_category_head` (adopt a listing's version or revert),
  `category_version`. `google_categories` lists Google's in a country.
- **Studies** need `sa:placement:study:read`: `catalog` lists the countries held, `study` reads one out of what is
  held and never spends; its notice says how many searches it lacks.
- **Pulls** buy the searches a study lacks and need `sa:placement:study:spend`. A pull is at a reach (depth and
  precision). `quote` first: the searches expected and at most, and the price of one. Then `pull`. Past its first
  round a pull that reaches the balance ends short, charged for what it bought.
- **The library**: `library`, `listing`; `publish_listing`, `publish_listing_version`, `publish_study` release to
  everyone for good, `withdraw_listing`, `withdraw_study` hide from whoever never used it. Published studies:
  `published_studies`, `published_study`, `quote_published_study`, `pull_published_study`.

Placement says where demand is; whether a city is worth opening in is also the playbook's question.
