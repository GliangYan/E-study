/**
 * The two sounds of typing a word: a low tap for a key that was wrong, and a
 * clear chime for a word typed through. Made on the spot out of the audio the
 * browser has; no sound file is loaded.
 *
 * The audio is made when the first sound is asked for, never before: a
 * browser lets a page make sound only once the person has touched it.
 */

export interface Sounds {
  /** A key was not the next letter. */
  wrong: () => void;
  /** The last letter was typed. */
  correct: () => void;
}

/** The pitch a note starts at, where it ends, how long it goes on for and from when. */
interface Note {
  from: number;
  to: number;
  seconds: number;
  after?: number;
}

/** The wrong key: something dropped on a table. */
const TAP: Note = { from: 196, to: 147, seconds: 0.16 };

/** The word typed through: two notes going up, the second held a little. */
const CHIME: Note[] = [
  { from: 784, to: 784, seconds: 0.12 },
  { from: 1046.5, to: 1046.5, seconds: 0.22, after: 0.1 },
];

/** The audio of the browser, where it has any and will give it. */
function theAudio(): AudioContext | undefined {
  try {
    return typeof AudioContext === 'undefined' ? undefined : new AudioContext();
  } catch {
    // A browser that will not make one: the typing goes on in silence.
    return undefined;
  }
}

/** Plays one note, not quite loud, and ending in silence so that it does not click. */
function play(context: AudioContext, note: Note): void {
  const now = context.currentTime + (note.after ?? 0);
  const oscillator = context.createOscillator();
  const gain = context.createGain();
  oscillator.frequency.setValueAtTime(note.from, now);
  if (note.to !== note.from)
    oscillator.frequency.linearRampToValueAtTime(note.to, now + note.seconds);
  gain.gain.setValueAtTime(0.18, now);
  gain.gain.linearRampToValueAtTime(0, now + note.seconds);
  oscillator.connect(gain);
  gain.connect(context.destination);
  oscillator.start(now);
  oscillator.stop(now + note.seconds);
}

/**
 * The sounds, made over the audio that `audio` gives. A browser that has none
 * — or that will not make one — leaves them silent, and nothing is thrown.
 */
export function createSounds(audio: () => AudioContext | undefined = theAudio): Sounds {
  let context: AudioContext | undefined;
  const out = (): AudioContext | undefined => {
    context ??= audio();
    // New audio is held back until the person has touched the page, and a key is a touch.
    if (context?.state === 'suspended') void context.resume().catch(() => undefined);
    return context;
  };
  const say = (notes: Note[]): void => {
    const made = out();
    if (made) for (const note of notes) play(made, note);
  };

  return {
    wrong: () => {
      say([TAP]);
    },
    correct: () => {
      say(CHIME);
    },
  };
}
