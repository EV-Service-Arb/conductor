"use client";

import { Accordion, AccordionContent, AccordionItem, AccordionTrigger, Badge, Card, CardContent, CardHeader, Input, PageFrame, SectionLabel, Skeleton } from "@evinvest/uikit";
import { useResource } from "@evinvest/api/react";
import { useState } from "react";

import { api } from "@/shared/api";
import { type T, useT, links } from "@/shared/i18n";
import { ViewLink } from "@/shared/lib/location";
import { CodeBlock } from "@/shared/ui/code-block";
import { ErrorState } from "@/shared/ui/error-state";

type Class = "read" | "write" | "spend" | "delete" | "send";
type Schema = Record<string, unknown>;
type Param = { name: string; in: string; required?: boolean; description?: string; schema?: Schema };
type Content = Record<string, { schema?: Schema }>;
type Operation = {
  operationId: string;
  summary?: string;
  description?: string;
  tags?: string[];
  parameters?: Param[];
  requestBody?: { content: Content };
  responses?: Record<string, { description?: string; content?: Content }>;
  "x-permission"?: string;
  "x-class": Class;
};
/** As `GET /openapi.json` answers it: the catalog merged, its paths absolute, each operation's class (`x-class`) set. */
type Document = { paths: Record<string, Partial<Record<(typeof METHODS)[number], Operation>>>; components: { schemas: Record<string, Schema> } };

const METHODS = ["get", "post", "put", "patch", "delete"] as const;

const CLASS: Record<Class, { tone: "neutral" | "info" | "warn" | "error"; name: (t: T) => string }> = {
  read: { tone: "neutral", name: (t) => t(links.api.read, "read") },
  write: { tone: "info", name: (t) => t(links.api.write, "write") },
  spend: { tone: "warn", name: (t) => t(links.api.spend, "spends") },
  delete: { tone: "error", name: (t) => t(links.api.delete, "deletes") },
  send: { tone: "error", name: (t) => t(links.api.send, "sends outside") },
};

/** The section an operation is listed under: a service's tag, else its path's first segment under `/api/v1`. */
function section(path: string, op: Operation): string {
  const tag = op.tags?.[0];
  if (tag !== undefined) return tag;
  const segment = path.split("/")[3];
  if (segment === undefined) throw new Error(`${path} is not under /api/v1`);
  return segment;
}

/** `schema` with each `$ref` put in place; one naming a schema already being put in stays a ref. */
function inline(schema: unknown, schemas: Record<string, Schema>, within: string[] = []): unknown {
  if (Array.isArray(schema)) return schema.map((s) => inline(s, schemas, within));
  if (typeof schema !== "object" || schema === null) return schema;
  const ref = (schema as Schema).$ref;
  if (typeof ref === "string") {
    const name = ref.replace("#/components/schemas/", "");
    if (within.includes(name)) return schema;
    const target = schemas[name];
    if (target === undefined) throw new Error(`${ref} is in no component`);
    return inline(target, schemas, [...within, name]);
  }
  return Object.fromEntries(Object.entries(schema).map(([k, v]) => [k, inline(v, schemas, within)]));
}

/** The operations the caller's permissions open, from the catalog the conductor merges (its own and each service's). */
export function ApiDocsView() {
  const t = useT();
  const doc = useResource(api, "/openapi.json");
  const [filter, setFilter] = useState("");
  const origin = typeof window === "undefined" ? "" : window.location.origin;
  return (
    <PageFrame breakpoint="md" title={t(links.api.title, "API")} description={t(links.api.description, "Every operation your account opens, as scripts and other apps call it.")} width="content">
      <Card className="gap-3 py-4">
        <CardHeader className="px-4">
          <SectionLabel>{t(links.api.auth, "Authentication")}</SectionLabel>
        </CardHeader>
        <CardContent className="flex flex-col gap-2 px-4 text-sm text-ink">
          <p>
            {t(links.api.auth.key, "Make a key under API keys on your")}{" "}
            <ViewLink className="underline" to={{ view: "account", params: {} }}>
              {t(links.api.auth.account, "account page")}
            </ViewLink>
            {t(links.api.auth.send, ". Send it on every request as a bearer: it acts as you, with your permissions, until you revoke it. Requests need no cookie and no CSRF header.")}
          </p>
          <CodeBlock>{`curl -H "Authorization: Bearer $SA_API_KEY" ${origin}/api/v1/me`}</CodeBlock>
          <p>
            {t(
              links.api.auth.level,
              "A key's level holds what spends, deletes or sends: such a call answers 403 with code held and the header x-sa-confirmation, an id. You are asked to run or refuse it in your alerts (the bell, Telegram); once you ran it, the same request sent again with that header runs, once. A level that lets it runs it at once. What a key spends comes from your credits and what you allocated to Service-Arb, never the rest of your wallet.",
            )}
          </p>
          <p>{t(links.api.auth.errors, "Every refusal is JSON: {\"code\", \"error\"}, code one a client acts on, error for a person.")}</p>
          <p>
            {t(links.api.auth.mcp, "The same key works on the MCP server, {mcp}.", { mcp: `${origin}/mcp` })}{" "}
            <ViewLink className="underline" to={{ view: "connect", params: {} }}>
              {t(links.api.auth.connect, "Connecting an AI")}
            </ViewLink>
          </p>
          <p>
            <a className="underline" href="/api/v1/openapi.json">
              {t(links.api.document, "The OpenAPI document")}
            </a>
          </p>
        </CardContent>
      </Card>
      <Input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={t(links.api.filter, "Filter: a path, an id, a word")} aria-label={t(links.api.filter, "Filter: a path, an id, a word")} />
      {doc.status === "error" ? <ErrorState failure={doc.failure} onRetry={doc.reload} /> : doc.status === "loading" ? <Skeleton className="h-64 w-full" /> : <Operations doc={doc.data as unknown as Document} filter={filter.trim().toLowerCase()} />}
    </PageFrame>
  );
}

function Operations({ doc, filter }: { doc: Document; filter: string }) {
  const sections = new Map<string, [string, string, Operation][]>();
  for (const [path, item] of Object.entries(doc.paths)) {
    for (const method of METHODS) {
      const op = item[method];
      if (op === undefined) continue;
      const hay = `${method} ${path} ${op.operationId} ${op.summary ?? ""} ${op.description ?? ""}`.toLowerCase();
      if (filter !== "" && !hay.includes(filter)) continue;
      const name = section(path, op);
      sections.set(name, [...(sections.get(name) ?? []), [method, path, op]]);
    }
  }
  return [...sections].map(([name, ops]) => (
    <Card key={name} className="gap-2 py-4">
      <CardHeader className="px-4">
        <SectionLabel>{name}</SectionLabel>
      </CardHeader>
      <CardContent className="px-4">
        <Accordion type="multiple">
          {ops.map(([method, path, op]) => (
            <AccordionItem key={`${method} ${path}`} value={`${method} ${path}`}>
              <AccordionTrigger>
                <span className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2 text-left">
                  <span className="w-14 shrink-0 font-mono text-xs uppercase text-ink-soft">{method}</span>
                  <span className="break-all font-mono text-sm">{path}</span>
                  <span className="text-sm text-ink-soft">{op.summary}</span>
                </span>
              </AccordionTrigger>
              <AccordionContent>
                <Detail method={method} op={op} schemas={doc.components.schemas} />
              </AccordionContent>
            </AccordionItem>
          ))}
        </Accordion>
      </CardContent>
    </Card>
  ));
}

function Detail({ method, op, schemas }: { method: string; op: Operation; schemas: Record<string, Schema> }) {
  const t = useT();
  const cls = CLASS[op["x-class"]];
  const ok = Object.entries(op.responses ?? {}).find(([status]) => status.startsWith("2"));
  const errors = Object.entries(op.responses ?? {})
    .filter(([status]) => !status.startsWith("2"))
    .map(([status, r]) => `${status} ${r.description ?? ""}`);
  const body = op.requestBody?.content["application/json"]?.schema;
  const answer = ok?.[1].content?.["application/json"]?.schema;
  return (
    <div className="flex flex-col gap-2 text-sm text-ink">
      <div className="flex flex-wrap items-center gap-2">
        <Badge tone={cls.tone}>{cls.name(t)}</Badge>
        <span className="font-mono text-xs text-ink-soft">{op.operationId}</span>
        {op["x-permission"] !== undefined && <span className="font-mono text-xs text-ink-soft">{op["x-permission"]}</span>}
      </div>
      {op.description !== undefined && <p className="whitespace-pre-line">{op.description}</p>}
      {(op.parameters ?? []).length > 0 && (
        <table className="w-full text-left text-xs">
          <tbody>
            {(op.parameters ?? []).map((p) => (
              <tr key={`${p.in} ${p.name}`} className="border-b border-border align-top">
                <th className="py-1 pr-3 font-mono font-medium">
                  {p.name}
                  {p.required === true ? "" : "?"}
                </th>
                <td className="py-1 pr-3 text-ink-soft">{p.in}</td>
                <td className="py-1 pr-3 font-mono text-ink-soft">{typeof p.schema?.type === "string" ? p.schema.type : ""}</td>
                <td className="py-1">{p.description}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {body !== undefined && <Shape title={t(links.api.body, "Body ({method})", { method: method.toUpperCase() })} schema={inline(body, schemas)} />}
      {answer !== undefined && <Shape title={t(links.api.answer, "Answer, {status}", { status: ok?.[0] ?? "" })} schema={inline(answer, schemas)} />}
      {ok !== undefined && answer === undefined && <p className="text-xs text-ink-soft">{`${ok[0]} ${ok[1].description ?? ""}`}</p>}
      {errors.length > 0 && <p className="text-xs text-ink-soft">{errors.join(" · ")}</p>}
    </div>
  );
}

function Shape({ title, schema }: { title: string; schema: unknown }) {
  return (
    <Accordion type="multiple">
      <AccordionItem value="shape">
        <AccordionTrigger>
          <span className="text-xs text-ink-soft">{title}</span>
        </AccordionTrigger>
        <AccordionContent>
          <CodeBlock>{JSON.stringify(schema, null, 2)}</CodeBlock>
        </AccordionContent>
      </AccordionItem>
    </Accordion>
  );
}
