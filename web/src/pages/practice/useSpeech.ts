import { useEffect, useMemo, useState } from 'react';
import { mediaPath } from '@/shared/api/practice';

type Line = { text: string; path?: string | null };

/** Hover never interrupts narration or an explicit click. Only the latest
 * hovered option is queued, and leaving discards that queued preview. */
function playerFor(reportUnavailable: (value: boolean) => void) {
  let audio: HTMLAudioElement | null = null;
  // Keep the utterance alive until its events arrive (including on Safari).
  let utterance: SpeechSynthesisUtterance | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let watchdog: ReturnType<typeof setTimeout> | undefined;
  let version = 0;
  let active: 'explicit' | 'preview' | null = null;
  let pending: Line | null = null;
  let ready = false;
  const cache = new Map<string, HTMLAudioElement>();

  const clearWatchdog = () => {
    clearTimeout(watchdog);
    watchdog = undefined;
  };
  const releaseAudio = () => {
    if (!audio) return;
    audio.onended = audio.onerror = audio.onplaying = null;
    audio.pause();
    audio = null;
  };
  const halt = () => {
    version += 1;
    clearWatchdog();
    releaseAudio();
    if (utterance) {
      utterance.onend = utterance.onerror = utterance.onstart = null;
      utterance = null;
      window.speechSynthesis?.cancel();
    }
    active = null;
  };
  const cancelPreview = () => {
    clearTimeout(timer);
    timer = undefined;
    pending = null;
    ready = false;
  };
  const stop = () => {
    cancelPreview();
    halt();
  };
  const drain = () => {
    if (!ready || !pending || active === 'explicit') return;
    const line = pending;
    cancelPreview();
    start(line, 'preview');
  };
  const start = (line: Line, kind: 'explicit' | 'preview') => {
    halt();
    reportUnavailable(false);
    const current = version;
    active = kind;
    const finish = () => {
      if (current !== version) return;
      clearWatchdog();
      releaseAudio();
      utterance = null;
      active = null;
      drain();
    };
    const fail = () => {
      if (current !== version) return;
      stop();
      reportUnavailable(true);
    };
    let usedFallback = false;
    const fallback = () => {
      if (current !== version || usedFallback) return;
      usedFallback = true;
      clearWatchdog();
      releaseAudio();
      const synth = window.speechSynthesis;
      if (!synth || !window.SpeechSynthesisUtterance) {
        fail();
        return;
      }
      const voice = new SpeechSynthesisUtterance(line.text);
      utterance = voice;
      voice.lang = 'en-US';
      voice.voice =
        synth.getVoices().find((v) => v.lang === 'en-US') ??
        synth.getVoices().find((v) => v.lang.startsWith('en')) ??
        null;
      voice.onend = finish;
      voice.onerror = fail;
      voice.onstart = clearWatchdog;
      watchdog = setTimeout(fail, 8000);
      try {
        synth.speak(voice);
        if (synth.paused) synth.resume();
      } catch {
        fail();
      }
    };
    const url = mediaPath(line.path);
    if (!url) {
      fallback();
      return;
    }
    const player = cache.get(url) ?? new Audio(url);
    audio = player;
    player.currentTime = 0;
    player.onended = finish;
    player.onerror = fallback;
    player.onplaying = clearWatchdog;
    watchdog = setTimeout(fallback, 8000);
    try {
      void player.play().catch(fallback);
    } catch {
      fallback();
    }
  };
  const play = (text: string, path?: string | null) => {
    cancelPreview();
    start({ text, path }, 'explicit');
  };
  const schedule = (text: string, path?: string | null) => {
    cancelPreview();
    pending = { text, path };
    timer = setTimeout(() => {
      ready = true;
      drain();
    }, 150);
  };
  const preload = (paths: (string | null | undefined)[]) => {
    const wanted = new Set(paths.map(mediaPath).filter((url) => url !== undefined));
    for (const url of cache.keys()) if (!wanted.has(url)) cache.delete(url);
    for (const url of wanted) {
      if (cache.has(url)) continue;
      const player = new Audio(url);
      player.preload = 'auto';
      cache.set(url, player);
    }
  };
  return { play, schedule, cancelPreview, stop, preload };
}

export function useSpeech() {
  const [unavailable, setUnavailable] = useState(false);
  const player = useMemo(() => playerFor(setUnavailable), []);
  useEffect(() => player.stop, [player]);
  return { ...player, unavailable };
}
