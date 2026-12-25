import { http } from '@/shared/api/http';
/**
 * Saying a word aloud with the voices the browser brings along — the natural
 * ones Edge has online, Chrome's own, the ones of macOS — in the accent, at
 * the speed and in the voice the settings choose.
 *
 * The browsers differ in how soon they know their voices and in how well they
 * take being interrupted, and all of that is kept in here. Whoever speaks asks
 * for a word and gets it said, or silence — never an error.
 */
import type { Accent, SpeechSettings } from './speechSettings';

/** What a page asks of the browser's speech. */
export interface Speaker {
  /** Says `text`, stopping first whatever was being said. Nothing when the sound is off. */
  speak: (text: string, manual?: boolean, after?: string, sentence?: boolean) => void;
  /** Stops whatever is being said. */
  stop: () => void;
  /** Whether the browser has an English voice at all. Where it has none, no word can be said. */
  hasEnglishVoice: () => boolean;
}

/** How long an utterance may go on for. A word is a second or two; one still going after that is stuck. */
const HUNG_MS = 8000;

/** How each accent is written where the browser is told which English to speak. */
const ACCENT_LANG: Readonly<Record<Accent, string>> = { us: 'en-US', uk: 'en-GB' };

/** The region each accent is under in the tag of a voice, whatever the spelling of the tag. */
const ACCENT_REGION: Readonly<Record<Accent, string>> = { us: 'us', uk: 'gb' };

/** Chrome's own voice for each accent. */
const GOOGLE_VOICE: Readonly<Record<Accent, string>> = {
  us: 'Google US English',
  uk: 'Google UK English Female',
};

/** The voice macOS is never without, for each accent — and its better editions, which go by the same name with a word after. */
const WELL_KNOWN: Readonly<Record<Accent, RegExp>> = {
  us: /^Samantha\b/i,
  uk: /^Daniel\b/i,
};

/** Edge's voices that sound least like a machine. They are online, and there only while the network is. */
const NATURAL = /\bnatural\b/i;

/** The language of a tag and its region, in one spelling: `['en', 'US']` out of `en_us`. */
function partsOf(tag: string): [language: string, region: string] {
  const [language = '', region = ''] = tag.trim().toLowerCase().replaceAll('_', '-').split('-');
  return [language, region];
}

/** Whether a voice is one of Edge's, by what it is called. */
export function isNatural(voice: SpeechSynthesisVoice): boolean {
  return NATURAL.test(voice.name);
}

/** Every voice that speaks English — any English — in the order the browser lists them. */
export function englishVoices(all: SpeechSynthesisVoice[]): SpeechSynthesisVoice[] {
  return all.filter((voice) => partsOf(voice.lang)[0] === 'en');
}

/**
 * The accent a voice speaks with, when it is one of the two — by the region
 * of its tag, however the tag is spelled. `null` for any other English.
 */
export function accentOf(voice: SpeechSynthesisVoice): Accent | null {
  const region = partsOf(voice.lang)[1];
  if (region === ACCENT_REGION.us) return 'us';
  if (region === ACCENT_REGION.uk) return 'uk';
  return null;
}

/** How well a voice of the accent reads a word: the lower, the better. */
function standing(voice: SpeechSynthesisVoice, accent: Accent): number {
  if (isNatural(voice)) return 0;
  if (voice.name === GOOGLE_VOICE[accent]) return 1;
  if (WELL_KNOWN[accent].test(voice.name)) return 2;
  return 3;
}

/**
 * The voice to say a word in: the one that was chosen, if the browser still
 * has it; else the best of the accent's — a natural voice of Edge's, then
 * Chrome's, then the one of macOS, then the first the browser lists, which is
 * the same one every time on that computer.
 *
 * `null` when the browser has no voice of the accent: the language alone is
 * given then, and the browser picks a voice for it.
 */
export function pickVoice(
  all: SpeechSynthesisVoice[],
  settings: SpeechSettings,
): SpeechSynthesisVoice | null {
  const english = englishVoices(all);
  const { voiceName } = settings;
  if (voiceName !== null) {
    const chosen = english.find((voice) => voice.name.toLowerCase() === voiceName.toLowerCase());
    if (chosen) return chosen;
  }
  const ofAccent = english.filter(
    (voice) => partsOf(voice.lang)[1] === ACCENT_REGION[settings.accent],
  );
  let best: SpeechSynthesisVoice | null = null;
  for (const voice of ofAccent) {
    if (best === null || standing(voice, settings.accent) < standing(best, settings.accent)) {
      best = voice;
    }
  }
  return best;
}

/**
 * A speaker over the browser's speech synthesis — or over none, where the
 * browser has none: it says nothing and throws nothing. The settings are
 * asked for each time a word is said, so that a change is heard on the very
 * next word.
 */
export function createSpeaker(
  synth: SpeechSynthesis | undefined,
  settings: () => SpeechSettings,
  report?: (message: string) => void,
): Speaker {
  // Held while it is being said. Safari forgets an utterance that nobody
  // holds, and it then never ends.
  const clips = new Map<string, Blob>();
  let request: AbortController | null = null;
  let objectUrl: string | null = null;
  let audio: HTMLAudioElement | null = null;
  let saying: SpeechSynthesisUtterance | null = null;
  let watchdog: ReturnType<typeof setTimeout> | undefined;

  const stop = (): void => {
    request?.abort();
    request = null;
    if (objectUrl) {
      URL.revokeObjectURL(objectUrl);
      objectUrl = null;
    }
    if (audio) {
      const old = audio;
      audio = null;
      old.onerror = null;
      old.pause();
      old.removeAttribute('src');
    }
    clearTimeout(watchdog);
    watchdog = undefined;
    // What was being said may still report that it ended. From here on that
    // is nothing of anybody's: `settled` looks at `saying` first.
    saying = null;
    // Always: Chrome's queue sticks otherwise, and it is what was said last that sticks it.
    synth?.cancel();
  };

  const failed = () => report?.('未能播放，请检查网络和浏览器声音权限，再点“再听一遍”。');
  const browser = (text: string, onFailed = failed, ended?: () => void) => {
    if (!synth || typeof SpeechSynthesisUtterance === 'undefined') {
      onFailed();
      return;
    }
    const now = settings();
    const utterance = new SpeechSynthesisUtterance(text);
    saying = utterance;
    utterance.lang = ACCENT_LANG[now.accent];
    utterance.rate = now.rate;
    // Read for each word: the browser learns its voices late.
    utterance.voice = pickVoice(synth.getVoices(), now);
    const settled = (): void => {
      // Another word may have been begun since; its watch is not this one's to end.
      if (saying !== utterance) return;
      clearTimeout(watchdog);
      watchdog = undefined;
      saying = null;
    };
    const error = () => {
      if (saying !== utterance) return;
      stop();
      onFailed();
    };
    utterance.onend = () => {
      if (saying !== utterance) return;
      settled();
      ended?.();
    };
    utterance.onerror = error;
    utterance.onstart = () => clearTimeout(watchdog);
    try {
      watchdog = setTimeout(error, HUNG_MS);
      synth.resume?.();
      synth.speak(utterance);
    } catch {
      error();
    }
  };
  const speak: Speaker['speak'] = (text, manual = false, after, sentence = false) => {
    stop();
    report?.('');
    const now = settings();
    if (!manual && !now.sound) return;
    const done = () => {
      if (after) speak(after, false, undefined, true);
    };
    if (typeof Audio === 'undefined') {
      browser(text, failed, done);
      return;
    }
    const player = new Audio();
    if (!player.canPlayType('audio/mpeg') && !player.canPlayType('audio/wav')) {
      browser(text, failed, done);
      return;
    }
    const nativeVoice = now.voiceName?.startsWith('system:')
      ? now.voiceName.slice(7)
      : now.accent === 'uk'
        ? 'Daniel'
        : 'Samantha';
    const play = (url: string, onFailure: () => void) => {
      audio = player;
      const fallback = () => {
        if (audio !== player) return;
        stop();
        onFailure();
      };
      player.onerror = fallback;
      player.onended = () => {
        if (audio === player) {
          stop();
          done();
        }
      };
      player.onplaying = () => {
        if (audio === player) clearTimeout(watchdog);
      };
      watchdog = setTimeout(fallback, 5000);
      player.src = url;
      player.playbackRate = now.rate;
      try {
        void player.play().catch((error: unknown) => {
          if (audio !== player) return;
          if (error instanceof DOMException && error.name === 'NotAllowedError') {
            stop();
            report?.('浏览器暂停了自动播放。点「再听一遍」开始朗读。');
            return;
          }
          fallback();
        });
      } catch {
        fallback();
      }
    };
    const dictionary = () =>
      play(
        'https://dict.youdao.com/dictvoice?audio=' +
          encodeURIComponent(text) +
          '&type=' +
          (now.accent === 'uk' ? '1' : '2'),
        () => browser(text, failed, done),
      );
    const native = (fallback: () => void) => {
      const key = nativeVoice + '|' + text;
      const playBlob = (blob: Blob) => {
        objectUrl = URL.createObjectURL(blob);
        play(objectUrl, fallback);
      };
      const hit = clips.get(key);
      if (hit) {
        playBlob(hit);
        return;
      }
      const controller = new AbortController();
      request = controller;
      async function fetchClip() {
        const { wav } = await http.post<{ wav: string }>(
          '/vocab/voice',
          { voice: nativeVoice, text },
          { signal: controller.signal, timeout: 10000 },
        );
        if (request !== controller) return;
        const bytes = Uint8Array.from(atob(wav), (c) => c.charCodeAt(0));
        const data = new Blob([bytes], { type: 'audio/wav' });
        if (data.size < 1000) {
          fallback();
          return;
        }
        if (clips.size >= 24) clips.delete(clips.keys().next().value ?? '');
        clips.set(key, data);
        playBlob(data);
      }
      void fetchClip().catch(() => {
        if (request === controller) fallback();
      });
    };
    if (sentence || now.voiceName?.startsWith('system:'))
      native(sentence ? () => browser(text, failed, done) : dictionary);
    else if (now.voiceName) browser(text, () => native(dictionary), done);
    else
      play(
        'https://dict.youdao.com/dictvoice?audio=' +
          encodeURIComponent(text) +
          '&type=' +
          (now.accent === 'uk' ? '1' : '2'),
        () => native(() => browser(text, failed, done)),
      );
  };
  return { speak, stop, hasEnglishVoice: () => englishVoices(synth?.getVoices() ?? []).length > 0 };
}
