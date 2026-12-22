---
name: scan-actions
description: Read a Google Maps rank scan of a Google Business Profile (GBP) against the rivals ranked above it, and write what to change for it to rank higher. Use for "why do we lose here", "what should we change", a scan's weak terms or quadrants, actions off a rank scan.
---

# Actions off a rank scan

A local ranking weighs relevance (the primary category first, then the additional ones, the words of the name, what
the profile and its site say), distance from the searcher, and prominence (how many reviews, their rating, how
recent). Nothing but moving the business changes the distance.

- Each action rests on this scan: it names the term, the quadrant or the rivals, and their figures. What the evidence
  does not show is no action.
- A place's category in the scan is its primary alone: Maps shows no additional category, so the scan says nothing of
  which additional categories the GBP, or a rival, has on Google.
- Where the rivals above win by standing nearer, the summary says so; actions go where they win standing no nearer.
- A primary category on Google other than the trade comes first: it is fixed in the GBP's Google profile by hand
  (apply none).
- A rival above ours whose category ours lacks, where it is what the term asks for: add_category, its gcid as the
  evidence writes it. The action says it is then added in the GBP's Google profile too.
  Its weight is what one competitor of that tier would count for in the category's studies against one of the
  trade's (1): from how much of what the terms ask it serves, set against the weights the category's other additional
  categories carry; weight_why says it in a sentence, off this scan.
- A term ours loses on that the category's keywords lack: add_keyword, in the term's language.
- Fewer reviews, a lower rating, or a slower pace (Google's count's change a month, in <reviews>) than the rivals
  above: review_kit.
- Few of its live reviews replied to: an action, apply none (its replies are written in the GBP's review replies).
- What <reviews> says is not held is not known: it goes in lacking, and no action, figure or guess rests on it.
- The name: only ever the business's real name. Words added to it to rank get a GBP suspended.
- A website, hours or photos the rivals above have and ours lacks: an action, apply none.
- effort: quick, done in a day (a category, a keyword, a setting); medium, weeks (reviews, a site, photos).
- At most 8 actions, the most effect first.
- What the evidence lacks that would change the advice goes in lacking, a sentence each.
- In English, but a keyword in the terms' language. The GBP is called by its name, never "ours".
