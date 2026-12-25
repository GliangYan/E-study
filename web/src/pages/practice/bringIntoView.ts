/**
 * Moving the page to what has just appeared out of reach: the verdict under
 * the last option, the summary that takes the round's place, the opening line
 * of the next turn. When the person asked for less motion, it moves at once.
 */
function motion(): ScrollBehavior {
  const still = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
  return still ? 'auto' : 'smooth';
}

export function bringIntoView(
  element: HTMLElement | null,
  block: 'nearest' | 'start' = 'nearest',
): void {
  // Without a layout to scroll — in a test — there is nothing to do.
  element?.scrollIntoView?.({ block, behavior: motion() });
}

/**
 * Takes the reader back up to where an element begins, when the page has been
 * scrolled past it — but never down: somebody who has not got there yet is
 * left to read from the top. The room kept for the header is whatever the
 * stylesheet gives the element as `scroll-margin-top`.
 */
export function backUpTo(element: HTMLElement | null): void {
  if (!element) return;
  const room = Number.parseFloat(getComputedStyle(element).scrollMarginTop) || 0;
  // How far the top of the element is above where it should sit.
  const passed = room - element.getBoundingClientRect().top;
  if (passed > 0) window.scrollBy({ top: -passed, behavior: motion() });
}
