"use client";

import { useResource } from "@evinvest/api/react";
import { Button, Spinner, Textarea, toast, useUndo } from "@evinvest/uikit";
import { Copy, PenLine } from "lucide-react";
import { useState } from "react";

import { windowKeys } from "@/entities/gmb";
import { usd, useSpendConfirm, useTokens } from "@/entities/tokens";
import { Refused, SA_BALANCE_SHORT, api, ok } from "@/shared/api";
import type { ReviewReplies, ReviewReply } from "@/shared/api/schema";
import type { ReviewDto } from "@/shared/api/services/review_archive";
import { type T, useT } from "@/shared/i18n";
import { failureText } from "@/shared/ui/failure-text";
import { FundOffer } from "@/shared/ui/fund";
import { notifyFailure } from "@/shared/ui/notify";

/** The most one press writes. */
const AT_ONCE = 20;

/** A track's replies, and what writes them. */
export interface Replies extends ReviewReplies {
  gmb: number;
  target: number;
  reload: () => void;
}

export const useReplies = (gmb: number) => useResource(api, "/gmbs/{id}/review_replies", { params: { path: { id: gmb } } });

const path = (r: Replies, review: ReviewDto) => ({ params: { path: { id: r.gmb, review: review.source_review_id } } });

const written = (r: Replies, review: ReviewDto, again: boolean) => ok(api.POST("/gmbs/{id}/review_replies/{review}", { ...path(r, review), body: { target: r.target, again } }));

const draftOf = (r: Replies, review: ReviewDto): ReviewReply | undefined => r.drafts.find((d) => d.review === review.source_review_id);

const price = (r: Replies, n: number, t: T) => (r.own ? t(windowKeys.reviews.replyOwn, "on your own model") : r.reply === null ? null : t(windowKeys.reviews.replyCost, "at most {n}", { n: usd(n * r.reply) }));

/** Writing at its price, told and agreed to first; `blocked`: why not now. */
function useWriting(r: Replies) {
  const t = useT();
  const held = useTokens();
  const spend = useSpendConfirm();
  const blocked = r.stuck ?? (!r.own && held.status === "ok" && held.data.reach <= 0 ? t(windowKeys.reviews.replyBroke, "Nothing left to spend") : null);
  return { ready: held.status === "ok", blocked, dialog: spend.dialog, ask: (n: number, act: () => Promise<void>) => void spend.ask(r.reply === null ? undefined : n * r.reply, act) };
}

/** Writes a review its first reply. */
export function DraftReply({ replies, review }: { replies: Replies; review: ReviewDto }) {
  const t = useT();
  const { ready, blocked, dialog, ask } = useWriting(replies);
  const [busy, setBusy] = useState(false);
  const write = async () => {
    setBusy(true);
    try {
      await written(replies, review, false);
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
      replies.reload();
    }
  };
  return (
    <>
      <Button size="xs" variant="ghost" disabled={busy || !ready} {...(blocked !== null && { disabledReason: blocked })} onClick={() => ask(1, write)}>
        {busy ? <Spinner aria-hidden /> : <PenLine aria-hidden />}
        {busy ? t(windowKeys.reviews.replyBusy, "Writing") : [t(windowKeys.reviews.draftReply, "Draft reply"), blocked === null && price(replies, 1, t)].filter(Boolean).join(" · ")}
      </Button>
      {dialog}
    </>
  );
}

/** A review's reply as it was drafted: edited in place, copied, written again. */
export function ReplyDraft({ replies, review }: { replies: Replies; review: ReviewDto }) {
  const draft = draftOf(replies, review);
  return draft === undefined ? null : <Editor replies={replies} review={review} draft={draft} />;
}

function Editor({ replies, review, draft }: { replies: Replies; review: ReviewDto; draft: ReviewReply }) {
  const t = useT();
  const push = useUndo();
  const { ready, blocked, dialog, ask } = useWriting(replies);
  const [busy, setBusy] = useState(false);
  const [body, setBody] = useState(draft.body);
  const [held, setHeld] = useState(draft.body);
  if (held !== draft.body) {
    setHeld(draft.body);
    setBody(draft.body);
  }
  const put = (to: string) => ok(api.PUT("/gmbs/{id}/review_replies/{review}", { ...path(replies, review), body: { body: to } })).finally(replies.reload);
  const keep = () => {
    if (body.trim() === "") setBody(draft.body);
    else if (body !== draft.body) put(body).catch((e: unknown) => notifyFailure(e, t));
  };
  const rewrite = async () => {
    setBusy(true);
    try {
      const was = body.trim();
      const { body: now } = await written(replies, review, true);
      const back = async (from: string, to: string) => {
        const { drafts } = await ok(api.GET("/gmbs/{id}/review_replies", { params: { path: { id: replies.gmb } } }));
        if (drafts.find((d) => d.review === draft.review)?.body !== from) throw new Error(t(windowKeys.reviews.replyMoved, "The reply changed since"));
        await put(to);
      };
      push({ label: t(windowKeys.reviews.replyRewritten, "Reply to {author} written again", { author: review.author }), undo: () => back(now, was), redo: () => back(was, now) });
    } catch (e) {
      notifyFailure(e, t);
    } finally {
      setBusy(false);
      replies.reload();
    }
  };
  return (
    <section className="flex flex-col gap-1.5">
      <Textarea rows={Math.min(8, Math.max(3, Math.ceil(body.length / 60)))} value={body} disabled={busy} onChange={(e) => setBody(e.target.value)} onBlur={keep} aria-label={t(windowKeys.reviews.replyText, "The reply to {author}", { author: review.author })} className="text-sm" />
      {draft.answers !== review.text && <p className="text-xs text-accent-warn">{t(windowKeys.reviews.replyStale, "The review was edited since this was written.")}</p>}
      <div className="flex flex-wrap items-center gap-1">
        <Button size="xs" variant="outline" disabled={busy || body.trim() === ""} onClick={() => void navigator.clipboard.writeText(body.trim()).then(() => toast(t(windowKeys.reviews.replyCopied, "Reply copied")))}>
          <Copy aria-hidden />
          {t(windowKeys.reviews.replyCopy, "Copy")}
        </Button>
        <Button size="xs" variant="ghost" disabled={busy || !ready} {...(blocked !== null && { disabledReason: blocked })} onClick={() => ask(1, rewrite)}>
          {busy ? <Spinner aria-hidden /> : <PenLine aria-hidden />}
          {busy ? t(windowKeys.reviews.replyBusy, "Writing") : [t(windowKeys.reviews.replyAgain, "Rewrite"), blocked === null && price(replies, 1, t)].filter(Boolean).join(" · ")}
        </Button>
      </div>
      {dialog}
    </section>
  );
}

/** What fails one review's reply and none of the others'. */
const ITS_OWN = ["bad_gateway", "conflict", "not_found"];

/** Writes each of `reviews` with no reply drafted one, at most `AT_ONCE`, in their order. */
export function DraftReplies({ replies, reviews }: { replies: Replies; reviews: readonly ReviewDto[] }) {
  const t = useT();
  const { ready, blocked, dialog, ask } = useWriting(replies);
  const [at, setAt] = useState<number | null>(null);
  const undrafted = reviews.filter((r) => draftOf(replies, r) === undefined);
  const now = undrafted.slice(0, AT_ONCE);
  const left = undrafted.length - now.length;
  const write = async () => {
    let n = 0;
    let why: unknown = null;
    for (const [i, review] of now.entries()) {
      setAt(i + 1);
      try {
        await written(replies, review, false);
        n += 1;
      } catch (e) {
        why = e;
        if (!(e instanceof Refused) || !ITS_OWN.includes(e.failure.code)) break;
      }
    }
    setAt(null);
    replies.reload();
    if (why === null) toast(t(windowKeys.reviews.repliesWritten, "{n, plural, one {# reply} other {# replies}} drafted", { n }));
    else {
      const text = why instanceof Refused ? failureText(why.failure, t) : String(why);
      const unfunded = why instanceof Refused && why.failure.code === SA_BALANCE_SHORT;
      toast.error(t(windowKeys.reviews.repliesPartly, "{n} of {of} replies drafted", { n, of: now.length }), {
        description: unfunded ? (
          <>
            {text} <FundOffer />
          </>
        ) : (
          text
        ),
      });
    }
  };
  if (undrafted.length === 0) return null;
  return (
    <>
      <Button size="xs" variant="outline" className="font-sans" disabled={at !== null || !ready} {...(blocked !== null && { disabledReason: blocked })} onClick={() => ask(now.length, write)}>
        {at !== null && <Spinner aria-hidden />}
        {at !== null
          ? t(windowKeys.reviews.repliesBusy, "Writing {at} of {of}", { at, of: now.length })
          : [t(windowKeys.reviews.draftReplies, "Draft {n, plural, one {# reply} other {# replies}}", { n: now.length }), left > 0 && t(windowKeys.reviews.repliesLeft, "{n} left over", { n: left }), blocked === null && price(replies, now.length, t)].filter(Boolean).join(" · ")}
      </Button>
      {dialog}
    </>
  );
}
