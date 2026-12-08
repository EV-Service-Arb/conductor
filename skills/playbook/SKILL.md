---
name: playbook
description: Answer a service-arbitrage question out of the playbook — Google Business Profiles (GBP/GMB), verification (video, live, instant), suspension, reviews, naming, categories, niches, VAs, contractors, splits, gmails, proxies, phones. Use for "do we have…", "what do they say about…", "answer from service-arb", a message that needs a reply, or anything else the playbook covers.
---

# service-arb

A knowledge base on running Google Business Profiles into subcontracted trade work, reached through the
`playbook` server's three tools: `playbook_search`, `playbook_read` and `playbook_guide`. Every claim in it links the second someone said
it, and the date. Answer from what they return, never from general knowledge: a gap filled from elsewhere
reads as the playbook's word. Without the tools, the server is not connected or not signed in: say that,
and stop.

> **The record tilts to the unusual.** What works goes unsaid as common knowledge; a failure gets
> told. One rejection story is an anecdote, never a requirement.

> **The reader decides.** Assume they are smarter than you, but with less context and less data. What you
> owe them is the part of the record that bears on where they stand now.

## Finding

- `playbook_search` the words a speaker would say, not the question's: people talk, and transcripts mishear. Alternate
  synonyms and likely mis-transcriptions in one pattern: `review(s)? (a|per) day|reviews? daily`. The hits come
  ranked and capped; take them in that order
- refused as too broad: pass one of the scopes the refusal names, or narrow the words
- `playbook_read` a chapter when a hit carries the answer and its lines cut off what was said around it
- advising rather than quoting: `playbook_guide` the page first. Its description lists the pages
- nothing after a rephrasing or two: the corpus is silent on it

## Weighing

Every hit's label says who backs it, how they know, how sure, how long ago, `init`: what it was worth
when said, and `norm`: what it is worth today. Higher is better. Norm decides the answer, not recency or how
vivid a story is.

- build from the highest norm down. Sources disagree on what is so: the higher one leads
- norm assumes the topic goes stale at its module's pace. Where this one plainly goes stale slower (a
  contractor's habits) or faster (a google loophole), weigh it by init and age instead
- `unscored` is the words as said, with nobody named: a quote for a claim something scored makes, never
  a weight of its own. Its label names the digest that says who spoke
- `unvetted` never becomes a checklist item or a "don't": it goes after the advice as a caveat, with who and when
- last pass: nothing dated after your newest citation says otherwise
- attribute each claim to who said it, from the label

## The answer

Three parts, split by `---`:
1. **sources**: numbered, best first. Each: the claim, who said it (Eric, a member by name), the date, its norm,
   the bare URL at the second on its own line. How sure, init or age go here, where they explain a norm. Unsourced: say whose it is ("Valera, unrecorded")
2. **advice**: no URLs, `[n]` into the sources. Say how strongly each point is backed, by norm alone. If we are not certain of user's exact situation, we should mention all options that may suit them and their trade-offs.
3. **leads**, at most three: what the reader should open or ask next, ranked by what it adds past this answer.
   A course lead is the skool.com lesson page, not its recording: it holds the video, links and the lessons
   beside it. A call mined dry adds nothing. A person, per [experts.md](experts.md), adds what nobody recorded. One
   line each: what they'd get, then the URL or handle (Eric doesn't need to be linked)

The corpus silent: say so, and name the nearest thing it does cover.
