// One small, versioned record per activity. Private browsing can deny storage.
const prefix = 'estudy.pages.v1.';
const volatile = new Map<string, string>();
export function read<T>(key: string, fallback: T): T {
  const name = prefix + key;
  try {
    const raw = volatile.get(name) ?? localStorage.getItem(name);
    if (!raw) return fallback;
    const decoded: unknown = JSON.parse(raw);
    if (Array.isArray(fallback) ? !Array.isArray(decoded) : typeof decoded !== typeof fallback)
      return fallback;
    // The record version is encoded in the key. Only rendering data is kept here.
    // oxlint-disable-next-line typescript/no-unsafe-type-assertion
    return decoded as T;
  } catch {
    return fallback;
  }
}
export function write(key: string, value: unknown) {
  const name = prefix + key,
    raw = JSON.stringify(value);
  try {
    localStorage.setItem(name, raw);
    volatile.delete(name);
  } catch {
    volatile.set(name, raw);
    document.documentElement.dataset.temporary = 'true';
  }
}
export function clearDemo() {
  try {
    for (const key of Object.keys(localStorage)) {
      if (
        key.startsWith(prefix) ||
        key.startsWith('estudy.words.undefined.') ||
        key === 'estudy.compiler.undefined'
      )
        localStorage.removeItem(key);
    }
  } catch {
    /* In-memory records expire on reload. */
  }
  location.reload();
}
