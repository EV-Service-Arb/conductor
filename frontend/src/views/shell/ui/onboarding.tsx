"use client";

import { PANEL } from "@config";
import { useResource } from "@evinvest/api/react";
import { Onboarding } from "@evinvest/uikit";
import { useState } from "react";

import { useAlerts } from "@/entities/alerts";
import { openWindow, useGmails } from "@/entities/gmb";
import { useTokens } from "@/entities/tokens";
import { AddGmailDialog } from "@/features/add-gmail";
import { api } from "@/shared/api";
import type { Alerts, Connections, Gmails, Tokens } from "@/shared/api/schema";
import { type T, useT } from "@/shared/i18n";
import { go } from "@/shared/lib/location";

import { onboarding as keys } from "../model/i18n";

type State = { gmails: Gmails; alerts: Alerts; connections: Connections; tokens: Tokens };

const gbpSet = (g: Gmails["gmbs"][number]) => g.readiness === null || !g.readiness.missing.some((m) => m === "category" || m === "areas");

/** What gets a new member running, in order; each done when the app's state says so. */
const STEPS: { id: string; title: (t: T) => string; description: (t: T) => string; done: (s: State) => boolean; go: (s: State, addGmail: () => void) => void }[] = [
  { id: "sign-in", title: (t) => t(keys.signIn, "Sign in"), description: (t) => t(keys.signIn.about, "You are in."), done: () => true, go: () => {} },
  {
    id: "gmail",
    title: (t) => t(keys.gmail, "Add a gmail"),
    description: (t) => t(keys.gmail.about, "The Google account that manages your GBPs: its inbox, its browser."),
    done: (s) => s.gmails.gmails.length > 0,
    go: (_, addGmail) => addGmail(),
  },
  {
    id: "gbp",
    title: (t) => t(keys.gbp, "Add a GBP"),
    description: (t) => t(keys.gbp.about, "Draft one, or add one already on Google."),
    done: (s) => s.gmails.gmbs.length > 0,
    go: () => openWindow({ kind: "add", at: {} }),
  },
  {
    id: "category",
    title: (t) => t(keys.category, "Set its category and areas"),
    description: (t) => t(keys.category.about, "Its trade in its country, and where it serves."),
    done: (s) => s.gmails.gmbs.some(gbpSet),
    go: (s) => {
      const gbp = s.gmails.gmbs[0];
      if (gbp === undefined) return openWindow({ kind: "add", at: {} });
      openWindow({ kind: "gbp", gmb: gbp.id, tab: "launch" });
    },
  },
  {
    id: "leads",
    title: (t) => t(keys.leads, "Choose where leads reach you"),
    description: (t) => t(keys.leads.about, "Telegram, push, Slack, a webhook: a lead waits on minutes."),
    // the account's own address is there from the start: a choice is any other that is reached
    done: (s) => s.alerts.destinations.some((d) => d.dead === null && !(d.method === "email" && d.title === s.alerts.email)),
    go: () => openWindow({ kind: "alerts", at: { settings: true } }),
  },
  {
    id: "claude",
    title: (t) => t(keys.claude, "Connect Claude"),
    description: (t) => t(keys.claude.about, "Run the operation from Claude: the connector or the plugin."),
    done: (s) => s.connections.connections.length > 0,
    go: () => go({ view: "connect", params: {} }),
  },
  ...(PANEL.walletPage
    ? [
        {
          id: "allocate",
          title: (t: T) => t(keys.allocate, "Move money to your SA account"),
          description: (t: T) => t(keys.allocate.about, "SA spends your credits, then this account."),
          done: (s: State) => s.tokens.wallet.state === "linked" && s.tokens.wallet.allocated > 0,
          go: () => go({ view: "wallet", params: {} }),
        },
      ]
    : []),
];

/** The ring while a step of `STEPS` is not done; nothing until all is read. */
export function ShellOnboarding() {
  const t = useT();
  const gmails = useGmails();
  const alerts = useAlerts();
  const connections = useResource(api, "/me/connections");
  const tokens = useTokens();
  const [addingGmail, setAddingGmail] = useState(false);
  // a read that failed shows where it is used; the ring waits for all of them
  if (gmails.status !== "ok" || alerts.status !== "ok" || connections.status !== "ok" || tokens.status !== "ok") return null;
  const state: State = { gmails: gmails.data, alerts: alerts.data, connections: connections.data, tokens: tokens.data };
  return (
    <>
      <Onboarding
        title={t(keys.title, "Getting started")}
        description={t(keys.description, "What gets you running")}
        steps={STEPS.map((s) => ({ id: s.id, title: s.title(t), description: s.description(t), done: s.done(state), onSelect: () => s.go(state, () => setAddingGmail(true)) }))}
      />
      <AddGmailDialog open={addingGmail} onOpenChange={setAddingGmail} onAdded={gmails.reload} />
    </>
  );
}
