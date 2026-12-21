"use client";

import "./globals.css";

// Next's built-in one injects its styles through innerHTML, which Trusted Types blocks, so a crash showed a blank page.
export default function GlobalError() {
  return (
    <html lang="en">
      <body className="grid min-h-svh place-items-center bg-background font-sans text-ink antialiased">
        <div className="grid gap-3 text-center">
          <h1 className="text-lg font-semibold">This page couldn’t load</h1>
          <p className="text-sm opacity-70">Reload to try again, or go back.</p>
          <div className="flex justify-center gap-2">
            <button type="button" className="rounded-md border px-3 py-1.5" onClick={() => location.reload()}>
              Reload
            </button>
            <button type="button" className="rounded-md border px-3 py-1.5" onClick={() => history.back()}>
              Back
            </button>
          </div>
        </div>
      </body>
    </html>
  );
}
