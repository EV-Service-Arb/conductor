import { MCP_URL, SUPPORT_URL } from "@/shared/config/legal";
import { DocList, DocPage, DocSection } from "@/shared/ui/doc-page";

const TOOLS: [string, string][] = [
  ["search", "Finds an operation; its answer says which tool runs it."],
  ["read", "Operations that only read and spend nothing."],
  ["write", "Changes that spend nothing and delete nothing."],
  ["spend", "Operations that buy with tokens: Google Places requests, model answers, browser and phone minutes, studies' searches."],
  ["delete", "Removes something."],
  ["send", "Sends something to someone outside: mail to Google support, a webhook, Slack, Discord or Telegram test."],
  ["execute, poll", "Code mode: a Starlark script over the same operations, for work that takes several calls."],
  ["playbook_search, playbook_read, playbook_guide", "The playbook: a knowledge base on running Google Business Profiles into subcontracted trade work, every claim linked to its dated source."],
];

const LEVELS: [string, string][] = [
  ["Ask me first (default)", "Whatever deletes, sends or spends is proposed and waits for you."],
  ["Spend on its own", "Claude may spend tokens without asking; it still asks before deleting or sending."],
  ["Act on its own", "Claude acts without asking."],
];

const PROMPTS = [
  "Which of my GBPs are still unverified, and what does the playbook say about video verification?",
  "Draft replies to my unanswered reviews on <GBP>.",
  "What would a study of plumbers in Lyon cost?",
];

export function ConnectView() {
  return (
    <DocPage title="Service-Arb in Claude">
      <p>
        Service-Arb runs Google Business Profiles and their landing sites in a trade and a city, and passes the work they bring to subcontracted tradespeople. The Claude connector gives Claude your operation: it looks at your GBPs, reviews, mail and studies, drafts and acts on them, and consults the playbook.
      </p>

      <DocSection title="Connect">
        <DocList
          items={[
            "Claude.ai, Desktop and mobile: open the Service-Arb listing in Claude's directory and press Connect. Sign in with Google, pick how far Claude acts on its own, and you are in.",
            <>
              Claude Code: <code className="rounded bg-hover px-1">claude mcp add --transport http service-arb {MCP_URL}</code>, or install the plugin.
            </>,
          ]}
        />
        <p>Any account can sign in. It holds a starting token balance, renewed daily, and sees only the operations its permissions open; site operations need a grant, asked for at /access.</p>
      </DocSection>

      <DocSection title="How far Claude acts on its own">
        <div className="overflow-x-auto">
          <table className="w-full text-left">
            <tbody>
              {LEVELS.map(([name, what]) => (
                <tr key={name} className="border-b border-border align-top">
                  <th className="py-2 pr-4 font-medium">{name}</th>
                  <td className="py-2">{what}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </DocSection>

      <DocSection title="Tools">
        <div className="overflow-x-auto">
          <table className="w-full text-left">
            <tbody>
              {TOOLS.map(([name, what]) => (
                <tr key={name} className="border-b border-border align-top">
                  <th className="py-2 pr-4 font-mono font-medium">{name}</th>
                  <td className="py-2">{what}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </DocSection>

      <DocSection title="Try asking">
        <DocList items={PROMPTS.map((p) => <em key={p}>{p}</em>)} />
      </DocSection>

      <DocSection title="Cost">
        <p>A token is worth $0.001, 1000 to the dollar. What something costs is quoted before it is bought, and nothing is bought below your balance.</p>
      </DocSection>

      <DocSection title="Revoke">
        <p>The connection stays until you revoke it under Connected apps on your account page. Signing out of the panel does not end it.</p>
      </DocSection>

      <DocSection title="More">
        <p>
          Support: <a className="underline" href={SUPPORT_URL}>{SUPPORT_URL}</a>. <a className="underline" href="/privacy">Privacy policy</a>.
        </p>
      </DocSection>
    </DocPage>
  );
}
