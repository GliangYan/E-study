import { beforeEach, describe, expect, it, vi } from 'vitest';

import {
  SPEECH_SETTINGS_KEY,
  defaultSpeechSettings,
  loadSpeechSettings,
  saveSpeechSettings,
} from './speechSettings';
import type { SpeechSettings } from './speechSettings';

// The real storage of the browser the tests run in: what a page gets.
const storage = window.localStorage;

/** What was kept under the settings' key, read back as JSON. */
function kept(): unknown {
  return JSON.parse(storage.getItem(SPEECH_SETTINGS_KEY) ?? 'null');
}

beforeEach(() => {
  storage.clear();
});

describe('the speech settings', () => {
  it('defaults when nothing is saved', () => {
    expect(loadSpeechSettings(storage)).toEqual({
      accent: 'us',
      rate: 1,
      voiceName: null,
      sound: true,
    });
    expect(loadSpeechSettings(storage)).toEqual(defaultSpeechSettings());
  });

  it('what was saved comes back', () => {
    const saved: SpeechSettings = {
      accent: 'uk',
      rate: 1.25,
      voiceName: 'Microsoft Sonia Online (Natural) - English (United Kingdom)',
      sound: false,
    };

    saveSpeechSettings(storage, saved);

    expect(loadSpeechSettings(storage)).toEqual(saved);
    // Kept as the settings themselves, under the key of their own, for whoever looks.
    expect(kept()).toEqual(saved);
    expect(storage.length).toBe(1);
  });

  it('saving again replaces what was there', () => {
    saveSpeechSettings(storage, { ...defaultSpeechSettings(), sound: false });
    saveSpeechSettings(storage, { ...defaultSpeechSettings(), rate: 0.75 });

    expect(loadSpeechSettings(storage)).toEqual({ ...defaultSpeechSettings(), rate: 0.75 });
  });

  it.each([
    '',
    '{not json',
    'null',
    '42',
    '"fast"',
    '[]',
    '"sound": true',
    '{"accent":"us","rate":1,',
  ])('fall back to the defaults when the record is broken: %j', (broken) => {
    storage.setItem(SPEECH_SETTINGS_KEY, broken);

    expect(loadSpeechSettings(storage)).toEqual(defaultSpeechSettings());
  });

  it('mends what is wrong in a record and keeps the rest', () => {
    storage.setItem(
      SPEECH_SETTINGS_KEY,
      JSON.stringify({ accent: 'fr', rate: 99, voiceName: 5, sound: 'yes' }),
    );

    expect(loadSpeechSettings(storage)).toEqual({
      accent: 'us',
      rate: 1.5,
      voiceName: null,
      sound: true,
    });
    // Kept together: what was right is left alone.
    storage.setItem(
      SPEECH_SETTINGS_KEY,
      JSON.stringify({ accent: 'uk', rate: 0.9, voiceName: 'Daniel', sound: false }),
    );
    expect(loadSpeechSettings(storage)).toEqual({
      accent: 'uk',
      rate: 0.9,
      voiceName: 'Daniel',
      sound: false,
    });
    // A voice that is no name is none at all: a number, or only spaces.
    storage.setItem(SPEECH_SETTINGS_KEY, JSON.stringify({ voiceName: '   ' }));
    expect(loadSpeechSettings(storage).voiceName).toBeNull();
  });

  it('brings a rate outside half to one and a half back', () => {
    const atRate = (rate: unknown) => {
      storage.setItem(SPEECH_SETTINGS_KEY, JSON.stringify({ rate }));
      return loadSpeechSettings(storage).rate;
    };

    expect(atRate(0.1)).toBe(0.5);
    expect(atRate(3)).toBe(1.5);
    expect(atRate(-2)).toBe(0.5);
    // The ends of the range are allowed.
    expect(atRate(0.5)).toBe(0.5);
    expect(atRate(1.5)).toBe(1.5);
    // What is not a number at all is the default.
    expect(atRate('fast')).toBe(1);
    expect(atRate(null)).toBe(1);
    expect(atRate(undefined)).toBe(1);
  });

  it('makes a rate that is not a number the default', () => {
    storage.setItem(SPEECH_SETTINGS_KEY, JSON.stringify({ rate: Number.NaN }));

    // JSON has no NaN: it is written as null, and read as no number at all.
    expect(loadSpeechSettings(storage).rate).toBe(1);
  });

  it('is the defaults when the storage cannot be read', () => {
    // A browser that keeps nothing — private mode, storage switched off.
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('The operation is insecure.');
    });

    expect(loadSpeechSettings(storage)).toEqual(defaultSpeechSettings());
  });

  it('throws nothing saving where it cannot be saved', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('QuotaExceededError');
    });

    expect(() =>
      saveSpeechSettings(storage, { ...defaultSpeechSettings(), sound: false }),
    ).not.toThrow();
  });
});
