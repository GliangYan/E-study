export const LOGIN_PATH = '/login';
export const REGISTER_PATH = '/register';
export const HOME_PATH = '/home';
/** Where a password is changed, and where a user on an initial password is held until it is. */
export const PASSWORD_PATH = '/account/password';

/**
 * Where a sign-in should send somebody: the address they were kept from, when
 * there is one worth going back to; the home page otherwise.
 */
export function destinationFrom(search: string): string {
  const asked = new URLSearchParams(search).get('from') ?? '';
  // Back to a sign-in page is no destination: it would send them in a circle.
  const page = asked.split(/[?#]/, 1)[0] ?? '';
  const worthGoingTo = isInsideTheSite(asked) && page !== LOGIN_PATH && page !== REGISTER_PATH;
  return worthGoingTo ? asked : HOME_PATH;
}

/**
 * Whether `path` is an address of this site and not of another one.
 *
 * A sign-in page sends people where a query parameter says to. That
 * parameter is anybody's to write, so it is read strictly: one leading slash
 * and no second one, in any form a browser would turn into one — `//host` and
 * `/\host` both leave the site — and nothing in it that a URL cannot hold.
 */
export function isInsideTheSite(path: string): boolean {
  return /^\/[^/\\]/.test(path) && !/[\s\\]/.test(path);
}
