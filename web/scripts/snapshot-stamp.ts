// Where the generated API types come from, and the stamp that says so.
//
// The interface document is committed as `contracts/openapi.json` (written by
// `make openapi`), and `web/src/shared/api/schema.d.ts` is generated from it
// (`npm run gen:api`). The first line of the generated file names the snapshot
// it was made from, by a digest of its text, so that a snapshot changed without
// the types following can be told apart.
//
// Node runs this file as it is: it strips the types itself. So only syntax
// that can be stripped is used here, and imports name their extension.

import { createHash } from 'node:crypto';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const web = fileURLToPath(new URL('..', import.meta.url));
const repository = path.join(web, '..');

export const snapshotPath = path.join(repository, 'contracts', 'openapi.json');
export const generatedPath = path.join(web, 'src', 'shared', 'api', 'schema.d.ts');

/** Enough of the digest to tell two snapshots apart, short enough to read. */
export function stampOf(snapshot: string | Uint8Array): string {
  const digest = createHash('sha256').update(snapshot).digest('hex').slice(0, 16);
  return `sha256:${digest}`;
}
