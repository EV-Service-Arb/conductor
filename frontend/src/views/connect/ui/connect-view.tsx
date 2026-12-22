import { MCP_URL, SUPPORT_URL } from "@/shared/config/legal";
import { cn } from "@evinvest/uikit";
import type { ReactNode } from "react";
import { CodeBlock } from "@/shared/ui/code-block";
import { DocList, DocPage, DocSection } from "@/shared/ui/doc-page";

const TOOLS: [string, string][] = [
  ["search", "Finds an operation; its answer says which tool runs it."],
  ["read", "Operations that only read and spend nothing."],
  ["write", "Changes that spend nothing and delete nothing."],
  ["spend", "Operations that buy: Google Places requests, model answers, browser and phone minutes, studies' searches."],
  ["delete", "Removes something."],
  ["send", "Sends something to someone outside: mail to Google support, a webhook, Slack, Discord or Telegram test."],
  ["execute, poll", "Code mode: a Starlark script over the same operations, for work that takes several calls."],
  ["playbook_search, playbook_read, playbook_guide", "The playbook: a knowledge base on running Google Business Profiles into subcontracted trade work, every claim linked to its dated source."],
];

const LEVELS: [string, string][] = [
  ["Ask me first (default)", "Whatever deletes, sends or spends waits for you. A client that asks you itself does so; any other call waits in your alerts, as below."],
  ["Spend on its own", "It may spend without asking; it still asks before deleting or sending."],
  ["Act on its own", "It acts without asking."],
];

const PROMPTS = [
  "Which of my GBPs are still unverified, and what does the playbook say about video verification?",
  "Draft replies to my unanswered reviews on <GBP>.",
  "What would a study of plumbers in Lyon cost?",
];

function Rows({ rows, mono }: { rows: [string, string][]; mono?: boolean }) {
  return (
    <div className="overflow-x-auto">
      <table className="w-full text-left">
        <tbody>
          {rows.map(([name, what]) => (
            <tr key={name} className="border-b border-border align-top">
              <th className={cn("py-2 pr-4 font-medium", mono && "font-mono")}>{name}</th>
              <td className="py-2">{what}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Code({ children }: { children: ReactNode }) {
  return <code className="rounded-control bg-muted px-1 break-all">{children}</code>;
}

const KEY = (
  <a className="underline" href="/user/account">
    an API key
  </a>
);

export function ConnectView() {
  return (
    <DocPage title="Connect Service-Arb">
      <p>
        Service-Arb runs Google Business Profiles and their landing sites in a trade and a city, and passes the work they bring to subcontracted tradespeople. Connected, an AI or an automation gets your operation: it looks at your GBPs, reviews, mail and studies, drafts and acts on them, and consults the playbook.
      </p>
      <p>
        Every client below reaches one MCP server, <Code>{MCP_URL}</Code>. It signs you in with Google and asks how far the client acts on its own; a client that sends a header instead takes an API key: make one under API keys on your <a className="underline" href="/user/account">account page</a>, pick how far it acts, and copy it (it is shown once).
      </p>

      <DocSection title="Claude">
        <DocList
          items={[
            "Claude.ai, Desktop and mobile: open the Service-Arb listing in Claude's directory and press Connect. Sign in with Google, pick how far Claude acts on its own, and you are in.",
            <>
              Claude Code: <Code>claude mcp add --transport http service-arb {MCP_URL}</Code>, or install the plugin.
            </>,
          ]}
        />
      </DocSection>

      <DocSection title="ChatGPT">
        <DocList
          items={[
            <>
              On <a className="underline" href="https://chatgpt.com/plugins">chatgpt.com/plugins</a>, press + and Add custom MCP server.
            </>,
            <>
              Server URL <Code>{MCP_URL}</Code>, authentication OAuth. ChatGPT registers itself; no client ID to paste.
            </>,
            "Accept the risk notice (I understand and want to continue), then Create as a plugin, install it, and sign in with Google when ChatGPT asks; pick how far it acts on its own.",
          ]}
        />
        <p>Not yet seen working end to end from ChatGPT: if it fails to connect, tell us at the support link below.</p>
      </DocSection>

      <DocSection title="Codex CLI">
        <CodeBlock>{`codex mcp add service-arb --url ${MCP_URL}
codex mcp login service-arb`}</CodeBlock>
        <p>The login opens your browser to sign in. With {KEY} instead, in <Code>~/.codex/config.toml</Code>:</p>
        <CodeBlock>{`[mcp_servers.service-arb]
url = "${MCP_URL}"
bearer_token_env_var = "SA_API_KEY"`}</CodeBlock>
      </DocSection>

      <DocSection title="Gemini CLI and Antigravity CLI">
        <CodeBlock>{`gemini mcp add --transport http service-arb ${MCP_URL}
# then, in Gemini CLI: /mcp auth service-arb`}</CodeBlock>
        <p>Antigravity CLI, Gemini CLI’s successor:</p>
        <CodeBlock>{`agy mcp add service-arb ${MCP_URL}
# then, in agy: /mcp, pick service-arb, Authenticate`}</CodeBlock>
        <p>
          With {KEY} instead, add <Code>{`-H "Authorization: Bearer $SA_API_KEY"`}</Code> to either command.
        </p>
      </DocSection>

      <DocSection title="n8n">
        <DocList
          items={[
            <>
              An AI Agent’s MCP Client Tool: endpoint <Code>{MCP_URL}</Code>, server transport HTTP Streamable, authentication Bearer Auth with {KEY}.
            </>,
            <>
              Or no agent: an HTTP Request node with Bearer Auth (the same key) on any operation of <a className="underline" href="/docs/api">the API</a>. What its level holds answers 403: send it again <a className="underline" href="#held">once you ran it</a>, with the same body and its <Code>x-sa-confirmation</Code> header (a Wait node, then the same request).
            </>,
          ]}
        />
      </DocSection>

      <DocSection title="Scripts, Zapier, a CRM">
        <p>
          Send {KEY} as <Code>Authorization: Bearer</Code> on every request. <a className="underline" href="/docs/api">The API docs</a> list every operation your account opens, with what each takes and answers.
        </p>
        <CodeBlock>{`curl -H "Authorization: Bearer $SA_API_KEY" ${new URL("/api/v1/me", MCP_URL).href}`}</CodeBlock>
      </DocSection>

      <DocSection title="How far it acts on its own">
        <Rows rows={LEVELS} />
        <p id="held">
          A call its level holds waits for you, whatever sent it, until you run or refuse it from your alerts: the bell here, or Telegram&apos;s buttons. Each says what would run, what it costs at most, which key or connection asks, and until when (an hour). Only you can run it; someone acting in your account cannot.
        </p>
        <CodeBlock>{`→ DELETE /api/v1/categories/gcid:plumber/FR
← 403 {"code": "held", …}   x-sa-confirmation: <id>
   (you press Run in your alerts)
→ the same request, with x-sa-confirmation: <id>
← 204   runs once; again, it is held anew`}</CodeBlock>
        <p>Over MCP, a client that cannot ask you itself gets the id as <Code>confirmation</Code> and makes the same call again with it.</p>
        <p>Any account can sign in. It sees only the operations its permissions open; site operations need a grant, asked for at /access.</p>
      </DocSection>

      <DocSection title="Tools">
        <Rows rows={TOOLS} mono />
      </DocSection>

      <DocSection title="Try asking">
        <DocList items={PROMPTS.map((p) => <em key={p}>{p}</em>)} />
      </DocSection>

      <DocSection title="Cost">
        <p>
          Prices are in US dollars, and what something costs is quoted before it is bought. It is paid from your daily credits first, then from what you allocated to Service-Arb in your wallet. A connected app or a key never draws on the rest of your wallet, and nothing is bought past what you can pay.
        </p>
      </DocSection>

      <DocSection title="Revoke">
        <p>A connection stays until you revoke it under Connected apps on your account page, a key until you revoke it under API keys. Signing out of the panel ends neither.</p>
      </DocSection>

      <DocSection title="More">
        <p>
          Support: <a className="underline" href={SUPPORT_URL}>{SUPPORT_URL}</a>. <a className="underline" href="/privacy">Privacy policy</a>.
        </p>
      </DocSection>
    </DocPage>
  );
}
