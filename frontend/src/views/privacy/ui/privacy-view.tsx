import { MCP_URL, OPERATOR, SUPPORT_URL } from "@/shared/config/legal";
import { DocList, DocPage, DocSection } from "@/shared/ui/doc-page";

const UPDATED = "2026-12-08";

export function PrivacyView() {
  return (
    <DocPage title="Privacy policy">
      <p className="text-ink-soft">Last updated {UPDATED}. Operated by {OPERATOR}, the Service-Arb panel at sa.evinvest.ltd and its Claude connector and plugin ({MCP_URL}).</p>

      <DocSection title="What we collect">
        <DocList
          items={[
            "Sign-in, which is evinvest.ltd's: your email address and name.",
            "What you add: Gmail accounts, their IMAP passwords, Google Maps keys, proxies, Business Profile clients, and your own Claude token or OpenAI key when you connect one. These are sealed at rest with XChaCha20-Poly1305.",
            "Your operation's records: Google Business Profiles and their documents, mail exchanged with Google, review replies, assistant chats, where your alerts are sent, and your token ledger.",
            "From Claude, when you connect it: only the tool calls it makes and their arguments. We do not read your conversations with Claude.",
            "Errors, sent to Sentry.",
          ]}
        />
      </DocSection>

      <DocSection title="How we use and store it">
        <p>Only to run your operation: show it, act on it as you or Claude ask, and charge tokens for what costs money. It is stored in the Service-Arb databases on our servers; secrets you add are sealed and read back only when an action needs them. Your own Claude token and OpenAI key are sealed once more under a key of their own, which only our custody service can unwrap, with a key held in Google Cloud KMS: one at a time, for a request of yours or your Gmail&apos;s mail, each time logged where our servers cannot alter it. We do not sell your data and do not use it to advertise.</p>
      </DocSection>

      <DocSection title="Who it is shared with">
        <p>Only as an action you or your Claude takes requires, or a destination you set up:</p>
        <DocList
          items={[
            "Google: Places, Maps, Business Profile, Gmail (IMAP and SMTP) and BigQuery billing.",
            "Anthropic and OpenAI: the assistant's and drafting models, or on your own key when you connect one.",
            "Multilogin and GoLogin: browsers and cloud phones.",
            "Telegram, Slack, Discord, webhooks, email and web push: the alerts you set up, sent to the destination you chose.",
            "Google Cloud (KMS, Cloud Run and Logging): custody, which holds the key your own Claude token and OpenAI key are sealed under and logs every time one is unwrapped. It sees which person, which credential and why, never the token or key itself.",
            "Sentry: error reports.",
            "The services behind the conductor (sites, review_archive, the playbook) are ours, not third parties.",
          ]}
        />
      </DocSection>

      <DocSection title="How long we keep it">
        <DocList
          items={[
            "A removed Gmail or GBP waits in the trash for the owner's keep-days, then is purged.",
            "The token ledger is append-only and kept.",
            "Custody's log of each unwrapping: 400 days, in a bucket nobody can shorten.",
            "A connected app's tokens last until you revoke it on your account page; signing out of the panel does not end it.",
            "Everything else, while your account exists.",
          ]}
        />
      </DocSection>

      <DocSection title="Contact">
        <p>
          Questions, access or deletion requests: <a className="underline" href={SUPPORT_URL}>{SUPPORT_URL}</a>.
        </p>
      </DocSection>
    </DocPage>
  );
}
