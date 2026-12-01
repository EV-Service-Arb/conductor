"use client";

import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import type { Locale } from "@/shared/i18n";

// lib.dom has no types for speech recognition; the part used here.
interface Recognition {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  onresult: ((e: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void) | null;
  onerror: ((e: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}
type RecognitionCtor = new () => Recognition;

const SPOKEN: Record<Locale, string> = { en: "en-US", ru: "ru-RU" };

function recognition(): RecognitionCtor | null {
  const w = window as unknown as { SpeechRecognition?: RecognitionCtor; webkitSpeechRecognition?: RecognitionCtor };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

const never = () => () => {};

export interface Voice {
  listening: boolean;
  /** `onSaid` gets everything said since, the words still being heard included, each time it grows. */
  start: (onSaid: (said: string) => void) => void;
  stop: () => void;
  /** Stops without the words still being heard. */
  cancel: () => void;
}

/**
 * Dictation through the browser's own recognition: Chrome streams the audio to Google. `null` where the
 * browser has none (Firefox).
 */
export function useVoice(locale: Locale, onFailed: (error: string) => void): Voice | null {
  const supported = useSyncExternalStore(never, () => recognition() !== null, () => false);
  const current = useRef<Recognition | null>(null);
  const [listening, setListening] = useState(false);
  useEffect(() => () => current.current?.abort(), []);
  if (!supported) return null;
  return {
    listening,
    start: (onSaid) => {
      const Ctor = recognition();
      if (Ctor === null) throw new Error("only started where supported");
      current.current?.abort();
      const r = new Ctor();
      r.lang = SPOKEN[locale];
      r.continuous = true;
      r.interimResults = true;
      r.onresult = (e) => onSaid(Array.from(e.results, (x) => x[0]!.transcript.trim()).join(" "));
      r.onerror = (e) => {
        if (e.error !== "no-speech" && e.error !== "aborted") onFailed(e.error); // both are a stop, not a failure
      };
      r.onend = () => {
        if (current.current === r) current.current = null;
        setListening(false);
      };
      current.current = r;
      r.start();
      setListening(true);
    },
    stop: () => current.current?.stop(),
    cancel: () => current.current?.abort(),
  };
}
