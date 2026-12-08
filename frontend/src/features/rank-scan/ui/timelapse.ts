"use client";

import { api, ok } from "@/shared/api";
import type { RankScan } from "@/shared/api/schema";
import type { Rank } from "@/shared/placement_overlay/placement_overlay";

import { band, pointsOf, readOf } from "../model/scan";

const SIZE = 720;
const FRAME_MS = 1200;
/** The bubbles' bands, as the map draws them: 1–3, 4–10, 11–D, past D. */
const FILL = ["#16a34a", "#eab308", "#f87171", "#dc2626"] as const;

/**
 * `scans` (one setup's, oldest first) as a video: a frame each, `target`'s rank for term `term` at each point, its date
 * and ATRP over it; WebM, as the browser records a canvas.
 */
export async function timelapse(scans: readonly RankScan[], target: string, term: number): Promise<Blob> {
  const frames = await Promise.all(
    scans.map(async (s) => {
      const r = await ok(api.GET("/scans/{id}", { params: { path: { id: s.id } } }));
      const [code, { points }] = await Promise.all([readOf(r.read), pointsOf(r.read.setup)]);
      return { s, points, ranks: code.ranks(target, term) as (Rank | null)[] };
    }),
  );
  const canvas = document.createElement("canvas");
  canvas.width = SIZE;
  canvas.height = SIZE;
  const ctx = canvas.getContext("2d")!;
  const all = frames[0]!.points;
  const [lats, lngs] = [all.map((p) => p.lat), all.map((p) => p.lng)];
  const [n, s, w, e] = [Math.max(...lats), Math.min(...lats), Math.min(...lngs), Math.max(...lngs)];
  const pad = 80;
  const span = Math.max(n - s, (e - w) * Math.cos((((n + s) / 2) * Math.PI) / 180)) || 1;
  const x = (lng: number) => pad + (((lng - w) * Math.cos((((n + s) / 2) * Math.PI) / 180)) / span) * (SIZE - 2 * pad);
  const y = (lat: number) => pad + ((n - lat) / span) * (SIZE - 2 * pad);
  const draw = (f: (typeof frames)[number]) => {
    ctx.fillStyle = "#111827";
    ctx.fillRect(0, 0, SIZE, SIZE);
    ctx.font = "600 20px system-ui";
    ctx.fillStyle = "#f9fafb";
    const atrp = f.s.figures?.atrp;
    ctx.fillText(`${new Date(f.s.started_at).toLocaleDateString()} · ${f.s.setup.terms[term]} · ATRP ${atrp === null || atrp === undefined ? "–" : atrp.toFixed(1)}`, 24, 40);
    f.points.forEach((p, i) => {
      const r = f.ranks[i] ?? null;
      ctx.beginPath();
      ctx.arc(x(p.lng), y(p.lat), 18, 0, 2 * Math.PI);
      ctx.fillStyle = r === null ? "#4b5563" : FILL[band(r)];
      ctx.fill();
      ctx.fillStyle = "#ffffff";
      ctx.font = "600 14px system-ui";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(r === null ? "" : r === "Past" ? `${f.s.setup.depth}+` : String(r.At), x(p.lng), y(p.lat));
      ctx.textAlign = "start";
      ctx.textBaseline = "alphabetic";
    });
  };
  const stream = canvas.captureStream(30);
  const recorder = new MediaRecorder(stream, { mimeType: "video/webm" });
  const chunks: Blob[] = [];
  recorder.ondataavailable = (ev) => chunks.push(ev.data);
  const done = new Promise<void>((resolve) => (recorder.onstop = () => resolve()));
  draw(frames[0]!);
  recorder.start();
  for (const f of frames) {
    draw(f);
    await new Promise((r) => setTimeout(r, FRAME_MS));
  }
  recorder.stop();
  await done;
  return new Blob(chunks, { type: "video/webm" });
}
