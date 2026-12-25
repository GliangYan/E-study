import { useEffect, useRef, useState } from 'react';
import type {
  ClipboardEvent,
  CompositionEvent,
  FormEvent,
  InputHTMLAttributes,
  KeyboardEvent,
} from 'react';

import { backspace, startState, step } from './followTyping';
import type { Modifiers, TypingState } from './followTyping';

/** How long a wrong key is shown red where it fell. */
export const WRONG_SHOWN_MS = 400;

/** A letter comes with none of the modifiers that turn a key into a shortcut. */
const NO_MODIFIERS: Modifiers = { ctrl: false, meta: false, alt: false };

/** What the typing of the word comes to. */
export interface TypingEvents {
  key?: (key: string) => void;
  /** A key was not the next character. It typed nothing. */
  wrong: (key: string) => void;
  /** The last character was typed. */
  complete: () => void;
  /** The word is given up on, by Tab or by the page's own button. It is shown whole. */
  giveUp: () => void;
  /** Enter or space, while the word stands whole: on to the next at once. */
  skip: () => void;
  /** Ctrl/Cmd + P: the word is read aloud again. */
  listen: () => void;
}

export interface FollowTyping {
  /** The word's own spelling of what has been typed. */
  typed: string;
  done: boolean;
  /** The key last got wrong, shown where it fell; `null` while none is. */
  slip: string | null;
  /** For the field that takes the keys. */
  inputProps: InputHTMLAttributes<HTMLInputElement>;
  /** Gives the word up: shows it whole, and tells of it. Nothing more is typed. */
  giveUp: () => void;
}

/**
 * Typing the word `target` after it, through a field that holds the keyboard
 * — also on a phone, where the keyboard comes up for a field and for nothing
 * else. The field's value is what was typed rightly: a wrong key is refused
 * by the typing itself, and pasting is not typing.
 *
 * A letter arrives in one of three ways, and all three are taken. A keyboard
 * on a computer sends a key for it. A keyboard on a phone sends no key worth
 * reading for most letters, and puts the letter into the field itself — that
 * is the browser's `input` event, not the one React makes up out of other
 * events. A keyboard that composes a word tells of the word only when it is
 * done composing it.
 *
 * The page mounts the field afresh for each word that comes, so nothing here
 * is begun again.
 */
export function useFollowTyping(target: string, on: TypingEvents): FollowTyping {
  const [state, setState] = useState<TypingState>(startState);
  const [slip, setSlip] = useState<string | null>(null);
  const fading = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // A word a keyboard has just finished composing. Some keyboards then tell of
  // it once more, as an ordinary letter put in: that is not a second typing.
  const composed = useRef<string | null>(null);

  useEffect(() => () => clearTimeout(fading.current), []);

  /** Types `keys` one after another, as a keyboard that sends several characters at once does. Says what was typed in the end. */
  const feed = (keys: string[], modifiers: Modifiers): string => {
    let current = state;
    for (const key of keys) {
      const pressed = step(current, target, key, modifiers);
      if (pressed.outcome !== 'ignored') on.key?.(key);
      if (pressed.outcome === 'wrong') {
        clearTimeout(fading.current);
        setSlip(key);
        fading.current = setTimeout(() => setSlip(null), WRONG_SHOWN_MS);
        on.wrong(key);
      } else if (pressed.outcome !== 'ignored') {
        current = pressed.state;
      }
    }
    if (current !== state) {
      // The right letter takes the place the wrong one was shown in.
      setSlip(null);
      setState(current);
      if (current.done) on.complete();
    }
    return current.typed;
  };

  /** The word is given up on: shown whole, and told of. */
  const giveUp = (): void => {
    setSlip(null);
    setState({ typed: target, done: true });
    on.giveUp();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    // Ctrl/Cmd + P would print the page; here it reads the word again.
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'p') {
      event.preventDefault();
      on.listen();
      return;
    }
    if (event.key === 'Tab' && !event.shiftKey) {
      event.preventDefault();
      giveUp();
      return;
    }
    if (state.done && (event.key === 'Enter' || event.key === ' ')) {
      event.preventDefault();
      on.skip();
      return;
    }
    if (event.key === 'Backspace') {
      event.preventDefault();
      setState(backspace(state));
      return;
    }
    // A shortcut, or a key that is no character, is the browser's business.
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (Array.from(event.key).length !== 1) return;
    // The page types the letter itself: the browser is not to put it in the field.
    event.preventDefault();
    feed([event.key], NO_MODIFIERS);
  };

  const onInput = (event: FormEvent<HTMLInputElement>): void => {
    // The browser has put something into the field itself. That is how a
    // keyboard on a phone tells of a letter.
    const native = event.nativeEvent;
    if (!(native instanceof InputEvent)) return;
    const field = event.currentTarget;
    if (native.inputType === 'insertText' && native.data !== null) {
      const again = composed.current === native.data;
      composed.current = null;
      field.value = again ? state.typed : feed(Array.from(native.data), NO_MODIFIERS);
    } else if (native.inputType === 'deleteContentBackward') {
      const left = backspace(state);
      setState(left);
      field.value = left.typed;
    } else {
      // A word being composed may still change, and nothing else that can be
      // done to a field is a letter typed: the field keeps what was typed rightly.
      field.value = state.typed;
    }
  };

  const onCompositionEnd = (event: CompositionEvent<HTMLInputElement>): void => {
    // The word is settled now, and is typed letter by letter like any other.
    const word = event.data;
    if (!word) return;
    composed.current = word;
    event.currentTarget.value = feed(Array.from(word), NO_MODIFIERS);
  };

  const onPaste = (event: ClipboardEvent<HTMLInputElement>): void => {
    // The word is to be typed a letter at a time.
    event.preventDefault();
  };

  return {
    typed: state.typed,
    done: state.done,
    slip,
    inputProps: {
      value: state.typed,
      onKeyDown,
      onInput,
      onCompositionEnd,
      onPaste,
      id: 'study-field',
      className: 'study-input',
      type: 'text',
      autoCapitalize: 'none',
      autoCorrect: 'off',
      spellCheck: false,
      inputMode: 'text',
      autoComplete: 'off',
      lang: 'en',
      'aria-label': '跟着敲这个词',
    },
    giveUp,
  };
}
