/**
 * The speech of the vocabulary study: a speaker, the voices the browser has,
 * and the settings — read from the browser when the page opens, held for as
 * long as it is open, and saved whenever they change.
 *
 * A page calls this once and hands the result down: the settings panel and
 * whoever speaks a word go by the same copy, so that moving the slider is
 * heard on the next word and not after a reload.
 */
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react';

import { createSpeaker, englishVoices } from './browserSpeech';
import type { Speaker } from './browserSpeech';
import {
  defaultSpeechSettings,
  loadSpeechSettings,
  saveSpeechSettings,
  speechSettingsOf,
} from './speechSettings';
import type { SpeechSettings } from './speechSettings';

export interface BrowserSpeech extends Speaker {
  notice?: string;
  /** The settings as held now. */
  settings: SpeechSettings;
  /** Changes what is held, and what the browser keeps of it. */
  changeSettings: (patch: Partial<SpeechSettings>) => void;
  /** The English voices the browser lists, in its own order: empty until it has loaded them. */
  voices: SpeechSynthesisVoice[];
  /** Asks for the voices again, for a browser that lists them late and does not say so. */
  refreshVoices: () => void;
}

/** What the browser keeps; `null` where it keeps nothing — storage switched off, or the page kept from using it. */
function theStorage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

/** The voices the browser lists now. */
function voicesNow(): SpeechSynthesisVoice[] {
  return englishVoices(window.speechSynthesis?.getVoices() ?? []);
}

/** The settings as one page holds them, with whoever is told when they change. */
class Held {
  settings: SpeechSettings;
  listeners = new Set<() => void>();

  constructor(settings: SpeechSettings) {
    this.settings = settings;
  }

  get = (): SpeechSettings => this.settings;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  change(patch: Partial<SpeechSettings>): void {
    // Mended on the way in as a record is on its way out: what is held is
    // always settings that can be used.
    this.settings = speechSettingsOf({ ...this.settings, ...patch });
    const storage = theStorage();
    if (storage) saveSpeechSettings(storage, this.settings);
    for (const listener of this.listeners) listener();
  }
}

export function useBrowserSpeech(systemOnly = false): BrowserSpeech {
  const [held] = useState(() => {
    const storage = theStorage();
    const initial = storage ? loadSpeechSettings(storage) : defaultSpeechSettings();
    if (systemOnly && initial.voiceName && !initial.voiceName.startsWith('system:'))
      initial.voiceName = initial.accent === 'uk' ? 'system:Daniel' : 'system:Samantha';
    return new Held(initial);
  });
  const settings = useSyncExternalStore(held.subscribe, held.get);
  const [notice, report] = useState('');
  const speaker = useMemo(() => createSpeaker(window.speechSynthesis, held.get, report), [held]);
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>(voicesNow);

  useEffect(() => {
    const synth = window.speechSynthesis;
    if (!synth) return undefined;
    // Chrome lists its voices only once they are loaded, and says so here.
    // Safari may never say so, and so they are also read now.
    const take = (): void => {
      setVoices(englishVoices(synth.getVoices()));
    };
    synth.addEventListener('voiceschanged', take);
    take();
    return () => {
      synth.removeEventListener('voiceschanged', take);
    };
  }, []);

  useEffect(() => {
    // Leaving the page stops what is being said.
    return () => {
      speaker.stop();
    };
  }, [speaker]);

  const changeSettings = useCallback(
    (patch: Partial<SpeechSettings>): void => {
      held.change(patch);
      if (!held.get().sound) speaker.stop();
    },
    [held, speaker],
  );

  return {
    ...speaker,
    notice,
    settings,
    changeSettings,
    voices,
    refreshVoices: () => {
      setVoices(voicesNow());
    },
  };
}
