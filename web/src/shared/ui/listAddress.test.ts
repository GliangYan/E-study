import { describe, expect, it } from 'vitest';

import { addressWith, pagingOf } from './listAddress';

describe('the page a list is on, read from its address', () => {
  it('is the first of twenty when the address says nothing', () => {
    expect(pagingOf('')).toEqual({ page: 1, pageSize: 20 });
  });

  it('is whatever the address says', () => {
    expect(pagingOf('?page=3&page_size=50')).toEqual({ page: 3, pageSize: 50 });
  });

  it('is the first one when the address names one that cannot be reached', () => {
    expect(pagingOf('?page=0').page).toBe(1);
    expect(pagingOf('?page=-2').page).toBe(1);
    expect(pagingOf('?page=next').page).toBe(1);
  });

  it('keeps the size of a page within what the backend answers', () => {
    expect(pagingOf('?page_size=500').pageSize).toBe(100);
    expect(pagingOf('?page_size=0').pageSize).toBe(1);
    expect(pagingOf('?page_size=many').pageSize).toBe(20);
  });

  it('leaves the filters to the page they belong to', () => {
    expect(pagingOf('?username=ada&status=disabled&page=2')).toEqual({ page: 2, pageSize: 20 });
  });
});

describe('the address of a list page with something changed in it', () => {
  it('changes what was asked and nothing else', () => {
    expect(addressWith('?username=ada&page=2', { page: 3 })).toBe('?username=ada&page=3');
  });

  it('takes a parameter out that is set to nothing', () => {
    // A filter taken out is a filter changed, so the page goes back to the first.
    expect(addressWith('?username=ada&page=2', { username: null })).toBe('');
    expect(addressWith('?username=ada', { username: '' })).toBe('');
  });

  it('leaves out what is there anyway when it is left out', () => {
    expect(addressWith('?page=1&page_size=20', { page: 1, page_size: 20 })).toBe('');
    expect(addressWith('?page=4&page_size=50', { page: 1 })).toBe('?page_size=50');
  });

  it('goes back to the first page when a filter changes', () => {
    // The list that was being paged through is gone.
    expect(addressWith('?status=disabled&page=4', { status: 'active' })).toBe('?status=active');
    expect(addressWith('?page=4&username=ada', { username: null })).toBe('');
  });

  it('stays on the page when only the page or its size changes', () => {
    expect(addressWith('?status=disabled&page=4', { page_size: 50 })).toBe(
      '?status=disabled&page=4&page_size=50',
    );
  });

  it('is nothing at all when nothing is left', () => {
    expect(addressWith('', { page: 1 })).toBe('');
  });
});
