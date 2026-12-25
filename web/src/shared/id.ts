/**
 * An id to tell attempts of the same thing apart, as the backend asks for one
 * when a result may be sent twice: a UUID made up by the page.
 *
 * `crypto.randomUUID` is the browser's own, where the page is allowed it. It
 * is withheld from pages that are not served securely, and every page can
 * have random bytes: the same UUID is made of those instead.
 */
export function newId(): string {
  if (typeof crypto.randomUUID === 'function') return crypto.randomUUID();

  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (byte, at) => {
    // The fourth version, and the variant the RFC asks for.
    const fixed = at === 6 ? (byte & 0x0f) | 0x40 : at === 8 ? (byte & 0x3f) | 0x80 : byte;
    return fixed.toString(16).padStart(2, '0') + ([3, 5, 7, 9].includes(at) ? '-' : '');
  }).join('');
}
