import { afterEach, expect, it, vi } from 'vitest';
import { backUpTo, bringIntoView } from './bringIntoView';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** The person's setting, as the page asks for it: `true` for less motion. */
function motion(reduced: boolean) {
  vi.stubGlobal('matchMedia', () => ({ matches: reduced }));
}

/** A real element, with the one method the page asks the browser to scroll it. */
function target() {
  const element = document.createElement('section');
  const scrollIntoView = vi.fn<Element['scrollIntoView']>();
  element.scrollIntoView = scrollIntoView;
  return [element, scrollIntoView] as const;
}

/** The box an element is laid out in, `top` pixels down the window and of no size. */
function boxAt(top: number): DOMRect {
  return {
    x: 0,
    y: top,
    width: 0,
    height: 0,
    top,
    right: 0,
    bottom: top,
    left: 0,
    toJSON: () => ({}),
  };
}

/**
 * The page as far as `backUpTo` sees it: an element whose top sits `top`
 * pixels from the top of the window, `room` pixels kept free for the header.
 */
function laidOut(top: number, room = '0px') {
  const element = document.createElement('section');
  element.getBoundingClientRect = () => boxAt(top);
  vi.stubGlobal('getComputedStyle', () => ({ scrollMarginTop: room }));
  const scrollBy = vi.fn<typeof window.scrollBy>();
  vi.spyOn(window, 'scrollBy').mockImplementation(scrollBy);
  return { element, scrollBy };
}

it('moves smoothly by default, and only as far as needed', () => {
  motion(false);
  const [element, scrollIntoView] = target();
  bringIntoView(element);
  bringIntoView(element, 'start');
  expect(scrollIntoView.mock.calls).toEqual([
    [{ block: 'nearest', behavior: 'smooth' }],
    [{ block: 'start', behavior: 'smooth' }],
  ]);
});

it('moves at once for somebody who asked for less motion', () => {
  motion(true);
  const [element, scrollIntoView] = target();
  bringIntoView(element);
  expect(scrollIntoView).toHaveBeenCalledWith({ block: 'nearest', behavior: 'auto' });
});

it('does nothing where there is no layout to scroll, as in a test', () => {
  vi.stubGlobal('matchMedia', undefined);
  const bare = document.createElement('section');
  Object.defineProperty(bare, 'scrollIntoView', { value: undefined });
  expect(() => {
    bringIntoView(null);
    bringIntoView(bare);
    backUpTo(null);
  }).not.toThrow();
});

it('takes the page back up to an element that has been scrolled past', () => {
  motion(false);
  const { element, scrollBy } = laidOut(-200, '84px');
  backUpTo(element);
  expect(scrollBy).toHaveBeenCalledExactlyOnceWith({ top: -284, behavior: 'smooth' });
});

it('never moves the page down, nor at all once the element is where it belongs', () => {
  motion(false);
  for (const top of [84, 300, 2000]) {
    const { element, scrollBy } = laidOut(top, '84px');
    backUpTo(element);
    expect(scrollBy).not.toHaveBeenCalled();
  }
});

it('goes back at once for somebody who asked for less motion', () => {
  motion(true);
  const { element, scrollBy } = laidOut(-120);
  backUpTo(element);
  expect(scrollBy).toHaveBeenCalledExactlyOnceWith({ top: -120, behavior: 'auto' });
});
