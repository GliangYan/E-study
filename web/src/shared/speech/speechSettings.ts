/**
 * How a word is said aloud: in which accent, how fast, in whose voice, and
 * whether at all.
 *
 * The settings are kept by the browser, under a key of their own. They are a
 * convenience and not a record: a voice is the browser's to give, so a
 * setting from another computer names one that is not there, and a record
 * that was cut short is no reason to start from the beginning again. What is
 * wrong in a record is mended; what is right in it is kept.
 */

export type Accent = 'us' | 'uk';

export interface SpeechSettings {
  accent: Accent;
  /** From half speed to one and a half. `1` is how the voice naturally speaks. */
  rate: number;
  /** What the browser calls the voice. `null` leaves the choice to `pickVoice`. */
  voiceName: string | null;
  /** Whether anything is said at all. */
  sound: boolean;
}

/** Where the browser keeps them. */
export const SPEECH_SETTINGS_KEY = 'estudy.speech';

const RATE_LEAST = 0.5;
const RATE_MOST = 1.5;
const DEFAULT_RATE = 1;

/** The settings of a browser that never was asked: American English, at its own pace, in the best voice there is. */
export function defaultSpeechSettings(): SpeechSettings {
  return { accent: 'us', rate: DEFAULT_RATE, voiceName: null, sound: true };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function rateOf(rate: unknown): number {
  if (typeof rate !== 'number' || !Number.isFinite(rate)) return DEFAULT_RATE;
  return Math.min(RATE_MOST, Math.max(RATE_LEAST, rate));
}

/**
 * The settings a record tells of, with what is wrong in them mended: a rate
 * outside half to one and a half is brought back to the nearer end; a rate
 * that is no number, a voice that is no name and an accent that is neither
 * are the defaults; the sound is on unless it was told off.
 */
export function speechSettingsOf(record: Record<string, unknown>): SpeechSettings {
  const { voiceName } = record;
  return {
    accent: record.accent === 'uk' ? 'uk' : 'us',
    rate: rateOf(record.rate),
    voiceName: typeof voiceName === 'string' && voiceName.trim() !== '' ? voiceName : null,
    sound: typeof record.sound === 'boolean' ? record.sound : true,
  };
}

/** What the browser kept under the key: nothing, when it kept nothing that reads as a record. */
function recordKept(storage: Storage): Record<string, unknown> {
  let kept: unknown;
  try {
    kept = JSON.parse(storage.getItem(SPEECH_SETTINGS_KEY) ?? 'null');
  } catch {
    // A browser that keeps nothing, or a record that is not whole.
    return {};
  }
  return isRecord(kept) ? kept : {};
}

/** The settings as the browser kept them — the defaults where it kept nothing, or nothing that can be used. */
export function loadSpeechSettings(storage: Storage): SpeechSettings {
  return speechSettingsOf(recordKept(storage));
}

/** Keeps the settings in the browser. Throws nothing where they cannot be kept: the page goes by them all the same while it is open. */
export function saveSpeechSettings(storage: Storage, settings: SpeechSettings): void {
  try {
    storage.setItem(SPEECH_SETTINGS_KEY, JSON.stringify(settings));
  } catch {
    // Private mode, or storage switched off.
  }
}
