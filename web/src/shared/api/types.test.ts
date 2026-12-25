// These assertions are checked by the type checker (`npm run typecheck`, part
// of `make lint-web`), not at run time: they hold the handy names in `types.ts`
// to the generated types they claim to be.

import type { components } from './schema';
import type { Data, PageResponse, Profile, Schema, TokenPair, UserView } from './types';
import { describe, expectTypeOf, it } from 'vitest';

describe('the names of the API shapes', () => {
  it('are the generated types, not copies', () => {
    expectTypeOf<Profile>().toEqualTypeOf<components['schemas']['Profile']>();
    expectTypeOf<TokenPair['user']>().toEqualTypeOf<Profile>();
    expectTypeOf<Data<'ApiEnvelope_TokenPair'>>().toEqualTypeOf<TokenPair>();
    expectTypeOf<Data<'ApiEnvelope_Nothing'>>().toEqualTypeOf<null>();
    expectTypeOf<Schema<'UserStatus'>>().toEqualTypeOf<'active' | 'disabled' | 'deleted'>();
  });

  it('describe a page around whatever rows it carries', () => {
    expectTypeOf<PageResponse<UserView>['items']>().toEqualTypeOf<UserView[]>();
    expectTypeOf<PageResponse<UserView>['total']>().toEqualTypeOf<number>();
    expectTypeOf<PageResponse<UserView>['page']>().toEqualTypeOf<number>();
    expectTypeOf<PageResponse<UserView>['page_size']>().toEqualTypeOf<number>();
  });
});
