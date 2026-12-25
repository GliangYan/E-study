import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { useBrowserSpeech } from './useBrowserSpeech';
import { SPEECH_SETTINGS_KEY, defaultSpeechSettings } from './speechSettings';
import type { SpeechSettings } from './speechSettings';

const EMMA = 'Microsoft Emma Online (Natural) - English (United States)';
const DANIEL = 'Daniel';
const THOMAS = 'Thomas';

const speak = vi.fn<(utterance: SpeechSynthesisUtterance) => void>();
const cancel = vi.fn<() => void>();

/** A voice as the browser lists one. */
function voice(name: string, lang: string): SpeechSynthesisVoice {
  return { voiceURI: name, name, lang, default: false, localService: true };
}

/** What the browser is told to say: a stand-in for the utterances it is given. */
const said: FakeUtterance[] = [];
class FakeUtterance {
  text: string;
  lang = '';
  voice: SpeechSynthesisVoice | null = null;
  rate = 1;
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(text: string) {
    this.text = text;
    said.push(this);
  }
}

/** The browser's speech synthesis: it lists what it is told to, and says when that changes. */
class FakeSynthesis extends EventTarget {
  listed: SpeechSynthesisVoice[] = [];
  speak = speak;
  cancel = cancel;
  getVoices = (): SpeechSynthesisVoice[] => this.listed;
}

const storage = window.localStorage;

/** What was kept under the settings' key, read back as JSON. */
function kept(): unknown {
  return JSON.parse(storage.getItem(SPEECH_SETTINGS_KEY) ?? 'null');
}

let synth: FakeSynthesis;

beforeEach(() => {
  vi.clearAllMocks();
  said.length = 0;
  storage.clear();
  synth = new FakeSynthesis();
  synth.listed = [voice(EMMA, 'en-US'), voice(THOMAS, 'fr-FR')];
  vi.stubGlobal('speechSynthesis', synth);
  vi.stubGlobal('SpeechSynthesisUtterance', FakeUtterance);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

const names = (voices: SpeechSynthesisVoice[]) => voices.map((one) => one.name);

it('lists the English voices the browser has, and lists them again when asked', () => {
  const { result } = renderHook(() => useBrowserSpeech());

  expect(names(result.current.voices)).toEqual([EMMA]);
  expect(result.current.hasEnglishVoice()).toBe(true);

  synth.listed = [voice(THOMAS, 'fr-FR'), voice(DANIEL, 'en-GB')];
  expect(names(result.current.voices)).toEqual([EMMA]);
  act(() => {
    result.current.refreshVoices();
  });
  expect(names(result.current.voices)).toEqual([DANIEL]);
});

it('lists the voices again when the browser says they have changed', () => {
  const { result } = renderHook(() => useBrowserSpeech());
  expect(names(result.current.voices)).toEqual([EMMA]);

  synth.listed = [voice(EMMA, 'en-US'), voice(DANIEL, 'en-GB')];
  act(() => {
    synth.dispatchEvent(new Event('voiceschanged'));
  });

  expect(names(result.current.voices)).toEqual([EMMA, DANIEL]);
});

it('goes by the settings the browser kept, and says the next word by a change at once', () => {
  const saved: SpeechSettings = { ...defaultSpeechSettings(), accent: 'uk', voiceName: DANIEL };
  storage.setItem(SPEECH_SETTINGS_KEY, JSON.stringify(saved));
  const { result } = renderHook(() => useBrowserSpeech());
  const daniel = voice(DANIEL, 'en-GB');
  const emma = voice(EMMA, 'en-US');
  synth.listed = [daniel, emma];

  expect(result.current.settings).toEqual(saved);
  act(() => {
    result.current.speak('cancel');
  });
  expect(said[0]).toMatchObject({ text: 'cancel', lang: 'en-GB', voice: daniel, rate: 1 });

  act(() => {
    result.current.changeSettings({ accent: 'us', rate: 0.7, voiceName: null });
  });

  expect(result.current.settings).toEqual({ ...defaultSpeechSettings(), rate: 0.7 });
  // Kept for the next time the page opens.
  expect(kept()).toEqual({ ...defaultSpeechSettings(), rate: 0.7 });
  // Said in the accent's own voice now, not the British one that was chosen.
  act(() => {
    result.current.speak('record');
  });
  expect(said[1]).toMatchObject({ text: 'record', lang: 'en-US', voice: emma, rate: 0.7 });
});

it('has what it is told to change mended, as a record read back would be', () => {
  const { result } = renderHook(() => useBrowserSpeech());

  act(() => {
    result.current.changeSettings({ rate: 99 });
  });

  expect(result.current.settings.rate).toBe(1.5);
  expect(kept()).toEqual({ ...defaultSpeechSettings(), rate: 1.5 });

  // No number at all is the default, and not an end of the range.
  act(() => {
    result.current.changeSettings({ rate: Number.NaN });
  });
  expect(result.current.settings.rate).toBe(1);
});

it('switching the sound off stops what is being said', () => {
  const { result } = renderHook(() => useBrowserSpeech());
  act(() => {
    result.current.speak('cancel');
  });
  cancel.mockClear();

  act(() => {
    result.current.changeSettings({ sound: false });
  });

  expect(cancel).toHaveBeenCalledTimes(1);
  act(() => {
    result.current.speak('record');
  });
  expect(speak).toHaveBeenCalledTimes(1);
  expect(said.map((one) => one.text)).toEqual(['cancel']);
});

it('leaving the page stops what is being said', () => {
  const { result, unmount } = renderHook(() => useBrowserSpeech());
  act(() => {
    result.current.speak('cancel');
  });
  cancel.mockClear();

  unmount();

  expect(cancel).toHaveBeenCalledTimes(1);
});

it('without speech synthesis there are no voices, and saying a word throws nothing', () => {
  vi.stubGlobal('speechSynthesis', undefined);

  const { result } = renderHook(() => useBrowserSpeech());

  expect(result.current.voices).toEqual([]);
  expect(result.current.hasEnglishVoice()).toBe(false);
  expect(() => {
    result.current.speak('cancel');
    result.current.stop();
    result.current.refreshVoices();
  }).not.toThrow();
  expect(speak).not.toHaveBeenCalled();
});
