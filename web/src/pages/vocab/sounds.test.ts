import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { createSounds } from './sounds';

/** A value an audio node can be told to take, and to move to, as far as the sounds ask of it. */
class FakeParam {
  value = 1;
  setValueAtTime = vi.fn<(value: number, at: number) => void>();
  linearRampToValueAtTime = vi.fn<(value: number, at: number) => void>();
  exponentialRampToValueAtTime = vi.fn<(value: number, at: number) => void>();
}

class FakeOscillator {
  type = 'sine';
  frequency = new FakeParam();
  connect = vi.fn<(to: unknown) => void>();
  start = vi.fn<(at?: number) => void>();
  stop = vi.fn<(at?: number) => void>();
}

class FakeGain {
  gain = new FakeParam();
  connect = vi.fn<(to: unknown) => void>();
}

/** The browser's audio, as far as the sounds ask of it. Every node it is asked to make is kept. */
class FakeAudioContext {
  static made: FakeAudioContext[] = [];
  state = 'suspended';
  currentTime = 0;
  destination = {};
  resume = vi.fn<() => Promise<void>>().mockResolvedValue(undefined);
  oscillators: FakeOscillator[] = [];
  gains: FakeGain[] = [];

  constructor() {
    FakeAudioContext.made.push(this);
  }

  createOscillator(): FakeOscillator {
    const node = new FakeOscillator();
    this.oscillators.push(node);
    return node;
  }

  createGain(): FakeGain {
    const node = new FakeGain();
    this.gains.push(node);
    return node;
  }
}

/** The one context the sounds made. */
function theContext(): FakeAudioContext {
  const [only, ...others] = FakeAudioContext.made;
  expect(others).toEqual([]);
  if (!only) throw new Error('no audio context was made');
  return only;
}

/** The note an oscillator was told to play: where its pitch starts and ends, and until when. */
function noteOf(oscillator: FakeOscillator | undefined): {
  from: number;
  to: number;
  until: number;
} {
  if (!oscillator) throw new Error('no note was made');
  const from = oscillator.frequency.setValueAtTime.mock.calls[0]?.[0];
  const last = oscillator.frequency.linearRampToValueAtTime.mock.calls.at(-1)?.[0];
  const until = oscillator.stop.mock.calls[0]?.[0];
  if (from === undefined || until === undefined) {
    throw new Error('the note was not told how to sound');
  }
  return { from, to: last ?? from, until };
}

beforeEach(() => {
  FakeAudioContext.made = [];
  vi.stubGlobal('AudioContext', FakeAudioContext);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

it('makes a low, falling tap for a wrong key', () => {
  createSounds().wrong();

  const tap = noteOf(theContext().oscillators[0]);
  expect(theContext().oscillators).toHaveLength(1);
  expect(tap.from).toBeLessThan(300);
  expect(tap.to).toBeLessThan(tap.from);
  // Short: a word may be typed at.
  expect(tap.until).toBeLessThanOrEqual(0.25);
});

it('makes a clear chime of two rising notes for a word typed through', () => {
  createSounds().correct();

  const [first, second, ...rest] = theContext().oscillators;
  expect(rest).toEqual([]);
  const low = noteOf(first);
  const high = noteOf(second);
  expect(low.from).toBeGreaterThan(400);
  expect(high.from).toBeGreaterThan(low.from);
  expect(high.until).toBeLessThanOrEqual(0.4);
});

it('ends each note in silence, so that it does not click', () => {
  const sounds = createSounds();
  sounds.wrong();
  sounds.correct();

  const { gains } = theContext();
  expect(gains.length).toBeGreaterThan(0);
  for (const { gain } of gains) {
    // Quiet from the start of its note, and nothing at its end.
    const [loud, from] = gain.setValueAtTime.mock.calls[0] ?? [];
    expect(loud).toBeGreaterThan(0);
    expect(loud).toBeLessThanOrEqual(0.3);
    expect(from).toBeGreaterThanOrEqual(0);
    expect(gain.linearRampToValueAtTime.mock.calls.at(-1)?.[0]).toBe(0);
  }
});

it('makes the audio when a sound is first asked for, not before, and keeps it', () => {
  const sounds = createSounds();
  expect(FakeAudioContext.made).toEqual([]);

  sounds.wrong();
  sounds.correct();

  expect(FakeAudioContext.made).toHaveLength(1);
});

it('asks the browser to let the sound out when it is holding it back', () => {
  const sounds = createSounds();
  sounds.correct();
  const context = theContext();
  // A browser holds new audio back until the person has touched the page.
  context.state = 'suspended';
  context.resume.mockClear();

  sounds.wrong();

  expect(context.resume).toHaveBeenCalledTimes(1);
});

it('does nothing, and throws nothing, where the browser has no audio', () => {
  vi.stubGlobal('AudioContext', undefined);

  const sounds = createSounds();

  expect(() => {
    sounds.correct();
    sounds.wrong();
  }).not.toThrow();
  expect(FakeAudioContext.made).toEqual([]);
});

/** What `new AudioContext()` is on a browser that has no more to give. */
function noAudio(): never {
  throw new Error('too many audio contexts are open');
}

it('throws nothing when the browser will not make audio', () => {
  vi.stubGlobal('AudioContext', noAudio);

  expect(() => {
    createSounds().wrong();
  }).not.toThrow();
});
