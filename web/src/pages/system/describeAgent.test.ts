import { describe, expect, it } from 'vitest';

import { CHROME_ON_MAC, SAFARI_ON_IPAD } from '@/test/fixtures';

import { describeAgent } from './describeAgent';

describe('what a browser says of itself, in a few words', () => {
  it('is the browser with its version, and what it runs on', () => {
    expect(describeAgent(CHROME_ON_MAC)).toBe('Chrome 131 · macOS');
    expect(describeAgent(SAFARI_ON_IPAD)).toBe('Safari 17 · iPad');
    expect(
      describeAgent(
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.2903.86',
      ),
    ).toBe('Edge 131 · Windows');
    expect(
      describeAgent(
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0',
      ),
    ).toBe('Firefox 133 · Windows');
    expect(
      describeAgent(
        'Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.6778.135 Mobile Safari/537.36',
      ),
    ).toBe('Chrome 131 · Android');
  });

  it('is what was said, as far as a line holds, when it is nothing known', () => {
    expect(describeAgent('curl/8.7.1')).toBe('curl/8.7.1');
    const long = 'estudy-sync/'.concat('x'.repeat(80));
    const said = describeAgent(long);

    expect(said.startsWith('estudy-sync/')).toBe(true);
    expect(said.length).toBeLessThan(long.length);
    expect(said.endsWith('…')).toBe(true);
  });

  it('is nothing when nothing was said', () => {
    expect(describeAgent('')).toBe('—');
    expect(describeAgent('   ')).toBe('—');
  });
});
