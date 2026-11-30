"use client";

import { Button, Card, CardContent, CardHeader, CardTitle } from "@evinvest/uikit";

import { account, useT } from "@/shared/i18n";
import { useButtonSize } from "@/shared/ui/touch";

/** How the reviews of all the caller's GBPs are replied to. */
export function RepliesCard() {
  const t = useT();
  const button = useButtonSize();
  return (
    <Card className="gap-3 py-4">
      <CardHeader className="px-4">
        <CardTitle className="text-xs font-medium uppercase tracking-wide text-ink-soft">{t(account.replies, "Replies to reviews")}</CardTitle>
      </CardHeader>
      <CardContent className="px-4">
        <Button variant="outline" size={button("sm")} planned={t(account.replies.auto.planned, "Write and post a reply to every new review by itself, on all your GBPs")}>
          {t(account.replies.auto, "Reply automatically")}
        </Button>
      </CardContent>
    </Card>
  );
}
