import '@testing-library/jest-dom/vitest';

import { cleanup, configure } from '@testing-library/react';
import { afterEach, vi } from 'vitest';

// Testing Library's automatic cleanup only registers itself when `afterEach` is a global.
// Tests here import from 'vitest' explicitly, so the hook is registered by hand.
//
// Nothing of the application is imported in this file on purpose. It runs
// before a test file's `vi.mock` calls have their effect, so anything imported
// here would be the real thing for every test, mock or no mock. State that
// must not carry over between tests is reset where the tests can see it:
// `renderApp` says who is signed in, and the session's own tests drop its token.
afterEach(() => {
  cleanup();
});

// A page is real code that a route loads when the route is first asked for, and
// the first test in a file to reach one pays for having it compiled, while
// every other file's tests are being run alongside. On a machine that is busy
// with other things that takes seconds; three were not always enough, and the
// test then failed as "unable to find" what it was waiting for. Six leave room
// for a machine four times as slow as an idle one, and stay below the timeout of
// a whole test (`vite.config.ts`). A wrong assertion still fails — six seconds
// later rather than one.
configure({ asyncUtilTimeout: 6000 });

// jsdom implements neither of these; Ant Design listens to both when laying out components.
const noop = (): void => {};

vi.stubGlobal('matchMedia', (query: string): MediaQueryList => ({
  matches: false,
  media: query,
  onchange: null,
  addListener: noop,
  removeListener: noop,
  addEventListener: noop,
  removeEventListener: noop,
  dispatchEvent: () => false,
}));

class ResizeObserverStub implements ResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

vi.stubGlobal('ResizeObserver', ResizeObserverStub);
