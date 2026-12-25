/**
 * What a browser says of itself — the `User-Agent` it sends, a line like
 * `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) … Chrome/131.0.0.0
 * Safari/537.36` — in the few words a person reads: `Chrome 131 · macOS`.
 *
 * The whole line stays available to whoever wants it (it is put in the
 * tooltip); this is what the column says.
 */

/** The most a line says of something it does not know. */
const UNKNOWN_MAX = 48;

interface Browser {
  name: string;
  version: string;
}

/**
 * The browser named in the line. Edge and the other browsers built on Chrome
 * say `Chrome` in it too, so they are asked first.
 */
function browserIn(agent: string): Browser | null {
  const known: [string, RegExp][] = [
    ['Edge', /Edg(?:e|A|iOS)?\/(\d+)/],
    ['Firefox', /Firefox\/(\d+)/],
    ['Chrome', /Chrome\/(\d+)/],
    ['Safari', /Version\/(\d+)[\d.]*.*Safari/],
  ];
  for (const [name, pattern] of known) {
    const version = pattern.exec(agent)?.[1];
    if (version) return { name, version };
  }
  return null;
}

/** What it runs on, as far as the line says. */
function systemIn(agent: string): string | null {
  if (/\biPad;/.test(agent)) return 'iPad';
  if (/\biPhone;/.test(agent)) return 'iPhone';
  if (/Android/.test(agent)) return 'Android';
  if (/Mac OS X/.test(agent)) return 'macOS';
  if (/Windows/.test(agent)) return 'Windows';
  if (/CrOS/.test(agent)) return 'ChromeOS';
  if (/Linux/.test(agent)) return 'Linux';
  return null;
}

/**
 * The browser and what it runs on, in a few words. What was said, as far as a
 * line holds, when it is nothing known; nothing when nothing was said.
 */
export function describeAgent(userAgent: string): string {
  const agent = userAgent.trim();
  if (!agent) return '—';

  const browser = browserIn(agent);
  if (!browser) {
    return agent.length > UNKNOWN_MAX
      ? `${Array.from(agent).slice(0, UNKNOWN_MAX).join('')}…`
      : agent;
  }
  const system = systemIn(agent);
  return system
    ? `${browser.name} ${browser.version} · ${system}`
    : `${browser.name} ${browser.version}`;
}
