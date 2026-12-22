/** A command or a document to copy whole: wrapped anywhere, so a phone shows all of it. */
export function CodeBlock({ children }: { children: string }) {
  return <pre className="whitespace-pre-wrap break-all rounded-panel border border-border bg-muted p-3 font-mono text-xs text-ink">{children}</pre>;
}
