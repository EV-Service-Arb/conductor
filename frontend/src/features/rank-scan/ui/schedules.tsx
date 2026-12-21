"use client";

import { Button, Input, NativeSelect, NativeSelectOption, RadioGroup, RadioGroupItem, cn } from "@evinvest/uikit";
import { useEffect, useState } from "react";

import { usd } from "@/entities/tokens";
import type { RankScanAlerts, RankScanSchedule, Setup, Via } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

import { quoteScan, scanKeys, scheduleScan, stopSchedule, useSchedules } from "../model/scan";

const EVERY = [1, 7, 14, 30] as const;

/** Tokens a schedule's runs cost a week and a month, at a run's orderings. */
const paced = (run: number, every: number) => ({ week: usd(Math.ceil((run * 7) / every)), month: usd(Math.ceil((run * 30) / every)) });

/**
 * GBP `gmb`'s schedules, each with its cost a week and a month, its alerts and its next run; and `setup` (the scan
 * read) offered to repeat, its cadence and its alerts said by the person: nothing is picked for them.
 */
export function Schedules({ gmb, setup, via }: { gmb: number; setup: Setup | null; via: Via | null }) {
  const t = useT();
  const locale = useLocale();
  const button = useButtonSize();
  const read = useSchedules(gmb);
  const all = read.status === "ok" ? read.data.schedules : [];
  const day = (at: string) => new Date(at).toLocaleDateString(locale, { dateStyle: "medium" });
  return (
    <section className="flex flex-col gap-2">
      <h3 className="text-sm font-semibold text-ink">{t(scanKeys.schedules, "Recurring")}</h3>
      {all.length > 0 && (
        <ul className="flex flex-col divide-y divide-border rounded-lg border border-border">
          {all.map((s) => (
            <li key={s.id} className={cn("flex flex-wrap items-baseline gap-x-3 gap-y-1 px-3 py-2 text-xs", s.stopped_at !== null && "text-ink-soft")}>
              <span className="min-w-0 flex-1 truncate text-ink">
                {s.setup.terms.join(", ")} · {s.setup.shape.kind === "square" ? `${s.setup.shape.side}×${s.setup.shape.side}` : `◎${s.setup.shape.rings}`} · {t(scanKeys.every, "every {n, plural, one {day} other {# days}}", { n: s.every_days })}
              </span>
              <span className="tabular-nums">{t(scanKeys.paced, "{week} a week · {month} a month", paced(s.run, s.every_days))}</span>
              <span>{alertsName(s.alerts, t)}</span>
              {s.stopped_at === null ? (
                <>
                  <span>{t(scanKeys.next, "next {at}", { at: day(s.next_at) })}</span>
                  <Button variant="outline" size={button("xs")} onClick={() => void stopSchedule(s.id).then(read.reload, (e: unknown) => notifyFailure(e, t))}>
                    {t(scanKeys.stopSchedule, "Stop")}
                  </Button>
                </>
              ) : (
                <span>{t(scanKeys.stopped, "stopped {at}: {why}", { at: day(s.stopped_at), why: s.why ?? "" })}</span>
              )}
            </li>
          ))}
        </ul>
      )}
      {setup !== null && <Repeat key={JSON.stringify([setup, via])} gmb={gmb} setup={setup} via={via} scheduled={all} onMade={read.reload} />}
    </section>
  );
}

function alertsName(a: RankScanAlerts, t: ReturnType<typeof useT>): string {
  return a.kind === "off" ? t(scanKeys.alerts.off, "no alerts") : t(scanKeys.alerts.drop, "alert at ATRP {n} places worse", { n: a.places });
}

/** `setup` scanned again every few days: cadence and alerts both the person's to pick. */
function Repeat({ gmb, setup, via, scheduled, onMade }: { gmb: number; setup: Setup; via: Via | null; scheduled: readonly RankScanSchedule[]; onMade: () => void }) {
  const t = useT();
  const size = useControlSize();
  const button = useButtonSize();
  const [every, setEvery] = useState<number | null>(null);
  const [alerts, setAlerts] = useState<"off" | "drop" | null>(null);
  const [places, setPlaces] = useState("");
  const [making, setMaking] = useState(false);
  const [run, setRun] = useState<number | null>(null);
  useEffect(() => {
    let live = true;
    quoteScan(setup, via).then(
      (q) => live && setRun(q.searches.first * q.search),
      (e: unknown) => live && notifyFailure(e, t),
    );
    return () => {
      live = false;
    };
    // keyed by the setup: one quote for it
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const running = scheduled.some((s) => s.stopped_at === null && s.via === via && JSON.stringify(s.setup) === JSON.stringify(setup));
  if (running) return null;
  const drop = Number(places);
  const said: RankScanAlerts | null = alerts === "off" ? { kind: "off" } : alerts === "drop" && drop > 0 ? { kind: "drop_by", places: drop } : null;
  const cost = every === null || run === null ? null : paced(run, every);
  return (
    <div className="flex flex-col gap-2 rounded-lg border border-dashed border-border p-3 text-sm">
      <p className="text-xs text-ink-soft">{t(scanKeys.repeat, "Repeat this scan's setup: its runs compare point by point.")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <NativeSelect size="sm" value={every === null ? "" : String(every)} onChange={(e) => setEvery(e.target.value === "" ? null : Number(e.target.value))} aria-label={t(scanKeys.every.pick, "How often")}>
          <NativeSelectOption value="">{t(scanKeys.every.pick, "How often")}</NativeSelectOption>
          {EVERY.map((n) => (
            <NativeSelectOption key={n} value={String(n)}>
              {t(scanKeys.every, "every {n, plural, one {day} other {# days}}", { n })}
            </NativeSelectOption>
          ))}
        </NativeSelect>
        <RadioGroup value={alerts ?? ""} onValueChange={(v) => setAlerts(v as "off" | "drop")} className="flex items-center gap-2">
          <label className="flex items-center gap-1 text-xs">
            <RadioGroupItem value="off" />
            {t(scanKeys.alerts.offPick, "No alerts")}
          </label>
          <label className="flex items-center gap-1 text-xs">
            <RadioGroupItem value="drop" />
            {t(scanKeys.alerts.dropPick, "Alert when ATRP is worse by")}
          </label>
        </RadioGroup>
        <span className="flex items-center gap-1 text-xs">
          <Input size={size} type="number" min={0.1} step={0.5} value={places} onChange={(e) => (setPlaces(e.target.value), setAlerts("drop"))} className="w-16 tabular-nums" />
          {t(scanKeys.alerts.places, "places")}
        </span>
      </div>
      {cost !== null && <p className="text-xs text-ink-soft tabular-nums">{t(scanKeys.paced.run, "{run} a run: {week} a week, {month} a month", { run: usd(run!), ...cost })}</p>}
      <Button
        size={button("sm")}
        disabled={every === null || said === null || making}
        onClick={() => {
          setMaking(true);
          scheduleScan(gmb, { setup, via, every_days: every!, alerts: said! }).then(
            () => (setMaking(false), onMade()),
            (e: unknown) => (setMaking(false), notifyFailure(e, t)),
          );
        }}
      >
        {t(scanKeys.schedule, "Schedule it: first run now")}
      </Button>
    </div>
  );
}
