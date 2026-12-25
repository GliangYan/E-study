import { http } from '@/shared/api/http';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { accentOf, createSpeaker, englishVoices, isNatural, pickVoice } from './browserSpeech';
import type { Speaker } from './browserSpeech';
import { defaultSpeechSettings } from './speechSettings';
import type { SpeechSettings } from './speechSettings';

const EMMA = 'Microsoft Emma Online (Natural) - English (United States)';
const DAVID = 'Microsoft David - English (United States)';
const GOOGLE_US = 'Google US English';
const GOOGLE_UK = 'Google UK English Female';
const SAMANTHA = 'Samantha';
const DANIEL = 'Daniel';

const speak = vi.fn<(utterance: SpeechSynthesisUtterance) => void>();
const cancel = vi.fn<() => void>();

/** What the browser was told, in the order it was told it. */
const told: string[] = [];

/** A voice as the browser lists one. */
function voice(name: string, lang: string): SpeechSynthesisVoice {
  return { voiceURI: name, name, lang, default: false, localService: true };
}

/** The names of the voices picked, for saying which one it was. */
const names = (voices: SpeechSynthesisVoice[]) => voices.map((one) => one.name);

/** The browser's speech synthesis, as far as a speaker asks of it. */
class FakeSynthesis extends EventTarget {
  pending = false;
  speaking = false;
  paused = false;
  onvoiceschanged: (() => void) | null = null;
  speak = speak;
  cancel = cancel;
  resume = vi.fn<() => void>();
  pause = vi.fn<() => void>();
  listed: SpeechSynthesisVoice[];

  constructor(listed: SpeechSynthesisVoice[]) {
    super();
    this.listed = listed;
  }

  getVoices = (): SpeechSynthesisVoice[] => this.listed;
}

/** The browser's speech synthesis, listing `listed`. */
function synthesis(listed: SpeechSynthesisVoice[]): SpeechSynthesis {
  return new FakeSynthesis(listed);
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

const us = defaultSpeechSettings();
const uk: SpeechSettings = { ...us, accent: 'uk' };

describe('the English voices', () => {
  it('only English voices are listed', () => {
    const listed = [
      voice('Thomas', 'fr-FR'),
      voice(GOOGLE_US, 'en-US'),
      voice(DANIEL, 'en_GB'),
      voice('Flo', 'en'),
      voice('Karen', 'en-AU'),
      voice('Paulina', 'pl-PL'),
    ];

    // Every kind of English, in the order the browser lists them, and nothing else.
    expect(names(englishVoices(listed))).toEqual([GOOGLE_US, DANIEL, 'Flo', 'Karen']);
    expect(englishVoices([])).toEqual([]);
  });
});

describe('which voice reads a word', () => {
  it('nothing when there is no English voice', () => {
    expect(pickVoice([], us)).toBeNull();
    expect(pickVoice([voice('Thomas', 'fr-FR'), voice('Paulina', 'pl-PL')], us)).toBeNull();
  });

  it('the saved voice wins', () => {
    const all = [voice(EMMA, 'en-US'), voice(DAVID, 'en-US'), voice(GOOGLE_US, 'en-US')];

    // Over the natural one, and over the browser's own favourite.
    expect(pickVoice(all, { ...us, voiceName: DAVID })?.name).toBe(DAVID);
    expect(pickVoice(all, { ...us, voiceName: GOOGLE_US })?.name).toBe(GOOGLE_US);
  });

  it('the saved voice is found whatever its case', () => {
    // Not the one the accent would have picked: it is the saving that finds it.
    const all = [voice(EMMA, 'en-US'), voice(DAVID, 'en-US')];

    expect(pickVoice(all, { ...us, voiceName: DAVID.toUpperCase() })?.name).toBe(DAVID);
    expect(
      pickVoice(all, { ...us, voiceName: 'microsoft david - english (united states)' })?.name,
    ).toBe(DAVID);
  });

  it('a saved voice that is no longer there is not waited for', () => {
    // Settings are kept by the browser; the list of voices is the computer's.
    const gone = { ...us, voiceName: 'A voice of another computer' };

    expect(pickVoice([voice(DAVID, 'en-US'), voice(EMMA, 'en-US')], gone)?.name).toBe(EMMA);
  });

  it("Edge's natural voices come first", () => {
    expect(pickVoice([voice(DAVID, 'en-US'), voice(EMMA, 'en-US')], us)?.name).toBe(EMMA);
    expect(pickVoice([voice(EMMA, 'en-US'), voice(DAVID, 'en-US')], us)?.name).toBe(EMMA);
    // Not one of the other accent, though: British English is asked for below.
    expect(pickVoice([voice(EMMA, 'en-US'), voice(DANIEL, 'en-GB')], uk)?.name).toBe(DANIEL);
    // Over Chrome's own voice too, whichever of the two the browser lists first.
    expect(pickVoice([voice(GOOGLE_US, 'en-US'), voice(EMMA, 'en-US')], us)?.name).toBe(EMMA);
  });

  it('then the well-known ones', () => {
    // Chrome's own voice, then the macOS one, then whatever there is.
    const mac = [
      voice('Microsoft Zira', 'en-US'),
      voice(SAMANTHA, 'en-US'),
      voice(GOOGLE_US, 'en-US'),
    ];
    expect(pickVoice(mac, us)?.name).toBe(GOOGLE_US);
    expect(pickVoice(mac.toReversed(), us)?.name).toBe(GOOGLE_US);

    expect(pickVoice([voice('Microsoft Zira', 'en-US'), voice(SAMANTHA, 'en-US')], us)?.name).toBe(
      SAMANTHA,
    );
    // The better editions of a voice go by the same name, with a word after it.
    expect(
      pickVoice([voice('Microsoft Zira', 'en-US'), voice('Samantha (Enhanced)', 'en-US')], us)
        ?.name,
    ).toBe('Samantha (Enhanced)');

    // The same for British English.
    const british = [voice(DANIEL, 'en-GB'), voice('Ryan', 'en-GB'), voice(GOOGLE_UK, 'en-GB')];
    expect(pickVoice(british, uk)?.name).toBe(GOOGLE_UK);
    expect(pickVoice(british.toReversed(), uk)?.name).toBe(GOOGLE_UK);
    expect(pickVoice([voice('Ryan', 'en-GB'), voice(DANIEL, 'en-GB')], uk)?.name).toBe(DANIEL);
  });

  it('then any voice of the accent', () => {
    // An American voice is not taken for British English, whatever its name.
    expect(pickVoice([voice(EMMA, 'en-US'), voice('Ryan', 'en-GB')], uk)?.name).toBe('Ryan');
    expect(pickVoice([voice('Karen', 'en-AU'), voice('Alex', 'en-US')], us)?.name).toBe('Alex');

    // The language tag may be written with underscores, or in capitals.
    expect(pickVoice([voice(DANIEL, 'en_gb')], uk)?.name).toBe(DANIEL);
    expect(pickVoice([voice(GOOGLE_US, 'EN-us')], us)?.name).toBe(GOOGLE_US);
  });

  it('among voices that are alike the first listed is taken', () => {
    // Whatever the browser lists first: the same one every time, on that computer.
    const zira = voice('Microsoft Zira', 'en-US');
    const mark = voice('Microsoft Mark', 'en-US');

    expect(pickVoice([zira, mark], us)?.name).toBe('Microsoft Zira');
    expect(pickVoice([mark, zira], us)?.name).toBe('Microsoft Mark');
  });

  it('with no voice of the accent the choice is left to the browser', () => {
    expect(pickVoice([voice(EMMA, 'en-US'), voice(GOOGLE_US, 'en-US')], uk)).toBeNull();
  });
});

describe('the voices the sound settings list', () => {
  it('know an accent’s own by the region of the tag, however it is spelled', () => {
    expect(accentOf(voice(EMMA, 'en-US'))).toBe('us');
    expect(accentOf(voice(DANIEL, 'en_gb'))).toBe('uk');
    // Australian English, and English with no region at all, is neither.
    expect(accentOf(voice('Karen', 'en-AU'))).toBeNull();
    expect(accentOf(voice('Flo', 'en'))).toBeNull();
  });

  it('know the natural voices of Edge by what they are called', () => {
    expect(isNatural(voice(EMMA, 'en-US'))).toBe(true);
    expect(
      isNatural(voice('Microsoft Sonia Online (Natural) - English (United Kingdom)', 'en-GB')),
    ).toBe(true);
    expect(isNatural(voice(DAVID, 'en-US'))).toBe(false);
  });
});

describe('a speaker', () => {
  let settings = defaultSpeechSettings();

  /** A speaker over a browser that lists `listed`. */
  function speakerOver(listed: SpeechSynthesisVoice[]): Speaker {
    return createSpeaker(synthesis(listed), () => settings);
  }

  beforeEach(() => {
    vi.clearAllMocks();
    told.length = 0;
    said.length = 0;
    settings = defaultSpeechSettings();
    speak.mockImplementation(() => {
      told.push('speak');
    });
    cancel.mockImplementation(() => {
      told.push('cancel');
    });
    vi.stubGlobal('SpeechSynthesisUtterance', FakeUtterance);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('speaking cancels what was being said', () => {
    const speaker = speakerOver([voice(GOOGLE_US, 'en-US')]);

    speaker.speak('cancel');
    speaker.speak('record');

    // Each time, what was being said is stopped first: Chrome's queue sticks otherwise.
    expect(told).toEqual(['cancel', 'speak', 'cancel', 'speak']);
    expect(said.map((one) => one.text)).toEqual(['cancel', 'record']);
  });

  it('the word is said by the voice chosen, in the language and at the speed chosen', () => {
    settings = { ...settings, accent: 'uk', rate: 0.8, voiceName: DANIEL };
    const daniel = voice(DANIEL, 'en-GB');

    speakerOver([daniel, voice(EMMA, 'en-US')]).speak('cancel');

    expect(said[0]).toMatchObject({ text: 'cancel', lang: 'en-GB', rate: 0.8, voice: daniel });
  });

  it('with no voice of the accent the language alone is given', () => {
    // British English is asked for; the browser has only an American voice.
    settings = { ...settings, accent: 'uk' };

    speakerOver([voice(EMMA, 'en-US')]).speak('cancel');

    expect(said[0]).toMatchObject({ lang: 'en-GB', voice: null, rate: 1 });
  });

  it('without speech synthesis nothing is thrown', () => {
    const speaker = createSpeaker(undefined, () => settings);

    expect(() => {
      speaker.speak('cancel');
      speaker.stop();
    }).not.toThrow();
    expect(speaker.hasEnglishVoice()).toBe(false);
    expect(speak).not.toHaveBeenCalled();
  });

  it('with the sound off nothing is said', () => {
    settings = { ...settings, sound: false };

    speakerOver([voice(GOOGLE_US, 'en-US')]).speak('cancel');

    expect(speak).not.toHaveBeenCalled();
    expect(said).toEqual([]);
  });

  it('stopping cancels what is being said', () => {
    const speaker = speakerOver([voice(GOOGLE_US, 'en-US')]);
    speaker.speak('cancel');
    cancel.mockClear();

    speaker.stop();

    expect(cancel).toHaveBeenCalledTimes(1);
  });

  it('says whether there is an English voice at all', () => {
    expect(speakerOver([]).hasEnglishVoice()).toBe(false);
    expect(speakerOver([voice('Thomas', 'fr-FR')]).hasEnglishVoice()).toBe(false);
    expect(
      speakerOver([voice('Thomas', 'fr-FR'), voice(SAMANTHA, 'en-US')]).hasEnglishVoice(),
    ).toBe(true);
  });

  it('a hung utterance is stopped after eight seconds', () => {
    // A word is a second or two; one that is still going after eight is stuck.
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const speaker = speakerOver([voice(GOOGLE_US, 'en-US')]);

    speaker.speak('cancel');
    vi.advanceTimersByTime(7999);
    expect(cancel).toHaveBeenCalledTimes(1);

    vi.advanceTimersByTime(1);
    expect(cancel).toHaveBeenCalledTimes(2);
  });

  it('an utterance that ends is not stopped later', () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const speaker = speakerOver([voice(GOOGLE_US, 'en-US')]);

    speaker.speak('cancel');
    said[0]?.onend?.();
    cancel.mockClear();
    vi.advanceTimersByTime(20_000);

    expect(cancel).not.toHaveBeenCalled();
  });

  it('an utterance that fails is not stopped later', () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const speaker = speakerOver([voice(GOOGLE_US, 'en-US')]);

    speaker.speak('cancel');
    said[0]?.onerror?.();
    cancel.mockClear();
    vi.advanceTimersByTime(20_000);

    expect(cancel).not.toHaveBeenCalled();
  });

  it('an utterance stopped for another one does not end the other one’s watch', () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const speaker = speakerOver([voice(GOOGLE_US, 'en-US')]);

    speaker.speak('cancel');
    // Its end may still be on its way when the next word begins.
    const endOfTheFirst = said[0]?.onend;
    speaker.speak('record');
    endOfTheFirst?.();
    cancel.mockClear();

    // The second word is stuck all the same, and is stopped in its turn.
    vi.advanceTimersByTime(8000);
    expect(cancel).toHaveBeenCalledTimes(1);
  });

  it('without a way to make an utterance nothing is thrown', () => {
    vi.unstubAllGlobals();

    const speaker = speakerOver([voice(GOOGLE_US, 'en-US')]);

    expect(() => {
      speaker.speak('cancel');
    }).not.toThrow();
    expect(speak).not.toHaveBeenCalled();
  });
});

it('uses dictionary audio automatically and on manual replay with automatic sound off', () => {
  const player = document.createElement('audio');
  player.canPlayType = () => 'probably';
  const play = vi.fn<HTMLAudioElement['play']>().mockResolvedValue(undefined);
  player.play = play;
  player.pause = vi.fn<() => void>();
  vi.stubGlobal('Audio', function () {
    return player;
  });
  const settings = defaultSpeechSettings();
  const speaker = createSpeaker(undefined, () => settings);
  try {
    speaker.speak('ice cream');
    expect(player.src).toBe('https://dict.youdao.com/dictvoice?audio=ice%20cream&type=2');
    settings.sound = false;
    settings.accent = 'uk';
    speaker.speak('cancel');
    expect(play).toHaveBeenCalledTimes(1);
    speaker.speak('cancel', true);
    expect(player.src).toContain('audio=cancel&type=1');
    expect(play).toHaveBeenCalledTimes(2);
  } finally {
    speaker.stop();
    vi.unstubAllGlobals();
  }
});

it('plays native WAV audio, chains the example, and reuses the cached recording', async () => {
  const player = document.createElement('audio');
  player.canPlayType = () => 'probably';
  const play = vi.fn<HTMLAudioElement['play']>().mockResolvedValue(undefined);
  player.play = play;
  player.pause = vi.fn<() => void>();
  const post = vi.spyOn(http, 'post').mockResolvedValue({ wav: btoa('RIFF' + 'a'.repeat(1200)) });
  vi.stubGlobal('Audio', function () {
    return player;
  });
  const original = URL;
  class ObjectUrl extends original {
    static override createObjectURL() {
      return 'blob:clip';
    }
    static override revokeObjectURL() {}
  }
  vi.stubGlobal('URL', ObjectUrl);
  const speaker = createSpeaker(undefined, () => ({
    ...defaultSpeechSettings(),
    voiceName: 'system:Daniel',
  }));
  try {
    speaker.speak('cancel', false, 'The customer called to cancel.');
    await vi.waitFor(() => expect(play).toHaveBeenCalledTimes(1));
    expect(player.src).toBe('blob:clip');
    player.dispatchEvent(new Event('ended'));
    await vi.waitFor(() => expect(play).toHaveBeenCalledTimes(2));
    expect(post.mock.calls[1]?.[1]).toEqual({
      voice: 'Daniel',
      text: 'The customer called to cancel.',
    });
    speaker.speak('cancel', true);
    expect(play).toHaveBeenCalledTimes(3);
    expect(post).toHaveBeenCalledTimes(2);
  } finally {
    speaker.stop();
    post.mockRestore();
    vi.unstubAllGlobals();
  }
});
