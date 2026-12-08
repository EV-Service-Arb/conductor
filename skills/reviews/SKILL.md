---
name: reviews
description: Service-Arb's review archive — reviews of tracked places captured over time, those that went (removed, suspended), reinstatement requests, whether reviews stick, scans, targets, captures, exports. Use for "reviews gone", "removed reviews", "suspended reviews", "reinstate", "do reviews stick", "scan", "review archive".
---

# Reviews

The review archive follows places' reviews on Google, each GBP's own and the places it tracks, and keeps every
version and a capture of each. Its operations are `review_archive_<id>`. Shared rules: the `service-arb` skill.

- **A member's view**: `review_archive_my_overview` (each gmail's GBPs and their tracked places),
  `review_archive_my_gmbs`, `review_archive_gmb_events` (reviews that appeared, went, came back),
  `review_archive_track_board` (a place's reviews: snapshotted, suspended, removed, reinstating),
  `review_archive_track_runs`, `review_archive_my_stick` (the share still listed after 1 to 90 days).
- **Acting**: `review_archive_reinstate` records that a removed review's reinstatement was asked of Google,
  `review_archive_withdraw_reinstatement` withdraws it; `review_archive_patch_track` switches a track or marks
  it a favorite. `review_archive_scan_track` scans now (spends, walk steps); `review_archive_relink_track` asks
  Google for the place again (Places).
- **Settings**: `review_archive_my_settings`, `review_archive_patch_my_settings`.
- **Operators** (`sa:review_archive:archive:operate`): targets (`review_archive_list_targets`,
  `review_archive_add_target`, `review_archive_scan_target`), `review_archive_list_reviews`,
  `review_archive_get_review`, `review_archive_stats`, `review_archive_export_zip`, `review_archive_capture_place`,
  webhooks.

Replying to a review is the `gbps` skill's.
