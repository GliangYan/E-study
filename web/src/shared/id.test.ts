import { afterEach, expect, it, vi } from 'vitest';

import { newId } from './id';

/** A UUID of the fourth version, written as the RFC has it. */
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

afterEach(() => {
  vi.unstubAllGlobals();
});

it('is a UUID, and never the same one twice', () => {
  const made = new Set(Array.from({ length: 50 }, () => newId()));

  expect(made.size).toBe(50);
  for (const id of made) expect(id).toMatch(UUID);
});

it('is the same UUID, made of random bytes, where the browser withholds randomUUID', () => {
  // A page that is not served securely: no randomUUID, and bytes still to be had.
  vi.stubGlobal('crypto', {
    getRandomValues: (bytes: Uint8Array): Uint8Array => {
      for (let at = 0; at < bytes.length; at += 1) bytes[at] = Math.floor(Math.random() * 256);
      return bytes;
    },
  });

  expect(newId()).toMatch(UUID);
});

it('sets the version and the variant of the UUID itself, whatever the bytes were', () => {
  // Every byte the same: only the places the RFC fixes may differ from it.
  vi.stubGlobal('crypto', { getRandomValues: (bytes: Uint8Array) => bytes.fill(0) });

  expect(newId()).toBe('00000000-0000-4000-8000-000000000000');

  vi.stubGlobal('crypto', { getRandomValues: (bytes: Uint8Array) => bytes.fill(255) });

  expect(newId()).toBe('ffffffff-ffff-4fff-bfff-ffffffffffff');
});
