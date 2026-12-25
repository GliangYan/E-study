import dayjs from 'dayjs';
import { describe, expect, it } from 'vitest';

import { changesOf, filtersOf, queryOf, resultNamed, tabOf } from './logAddress';
import { textInAddress } from './logTime';

describe('what the page of logs keeps in its address', () => {
  it('says which list is shown, and the login attempts when it says nothing', () => {
    expect(tabOf('')).toBe('login');
    expect(tabOf('?tab=operation')).toBe('operation');
    expect(tabOf('?tab=something-else')).toBe('login');
  });

  it('is read as the filters it names, and what makes no sense is left out', () => {
    const from = dayjs('2026-12-01T00:00:00');
    const filters = filtersOf(
      `?username=grace&result=failure&from=${encodeURIComponent(textInAddress(from))}&module=role`,
    );

    expect(filters.username).toBe('grace');
    expect(filters.result).toBe('failure');
    expect(filters.from?.format('YYYY-MM-DD HH:mm:ss')).toBe('2026-12-01 00:00:00');
    expect(filters.module).toBe('role');

    const nonsense = filtersOf('?result=maybe&from=yesterday&to=');
    expect(nonsense.result).toBeUndefined();
    expect(nonsense.from).toBeUndefined();
    expect(nonsense.to).toBeUndefined();
  });

  it('is written with only what is chosen, so that the address says nothing about the rest', () => {
    expect(changesOf({ username: '  ', module: '' })).toEqual({
      username: null,
      result: null,
      from: null,
      to: null,
      module: null,
    });
    const changes = changesOf({ username: ' ada ', result: 'success', module: 'role' });
    expect(changes.username).toBe('ada');
    expect(changes.result).toBe('success');
    expect(changes.module).toBe('role');
  });

  it('is asked of the backend under the backend’s own names, and never a module for the login attempts', () => {
    const paging = { page: 2, pageSize: 50 };
    const filters = { username: 'ada', module: 'role' };

    expect(queryOf('login', paging, filters)).toEqual({ page: 2, pageSize: 50, username: 'ada' });
    expect(queryOf('operation', paging, filters)).toEqual({
      page: 2,
      pageSize: 50,
      username: 'ada',
      module: 'role',
    });
  });

  it('reads a result only from the two words that are one', () => {
    expect(resultNamed('success')).toBe('success');
    expect(resultNamed('failure')).toBe('failure');
    expect(resultNamed('all')).toBeUndefined();
    expect(resultNamed(null)).toBeUndefined();
  });
});
