import { renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { Can } from '@/auth/Can';
import { destinationFrom, isInsideTheSite } from '@/auth/destination';
import { usePermission } from '@/auth/usePermission';
import { useAuthStore } from '@/auth/store';
import { profile } from '@/test/fixtures';
import { renderWithProviders } from '@/test/render';

describe('who may do what', () => {
  it('allows what the user holds', () => {
    useAuthStore.setState({
      user: profile({ permissions: ['system:user:view'] }),
      status: 'authenticated',
    });

    const permission = renderHook(() => usePermission()).result.current;

    expect(permission.has('system:user:view')).toBe(true);
    expect(permission.has('system:user:create')).toBe(false);
  });

  it('allows the super administrator everything, now and later', () => {
    useAuthStore.setState({
      user: profile({ is_superuser: true, permissions: ['*'] }),
      status: 'authenticated',
    });
    const byFlag = renderHook(() => usePermission()).result.current;

    // The backend names the super administrator two ways; either is enough.
    useAuthStore.setState({ user: profile({ permissions: ['*'] }) });
    const byWildcard = renderHook(() => usePermission()).result.current;

    for (const permission of [byFlag, byWildcard]) {
      expect(permission.has('system:user:view')).toBe(true);
      expect(permission.has('a:permission:nobody:has:heard:of')).toBe(true);
      expect(permission.isSuperuser).toBe(true);
    }
  });

  it('allows a visitor nothing', () => {
    useAuthStore.setState({ user: null, status: 'anonymous' });

    const permission = renderHook(() => usePermission()).result.current;

    expect(permission.has('system:user:view')).toBe(false);
    expect(permission.isSuperuser).toBe(false);
  });

  it('knows the data scope the user sees', () => {
    useAuthStore.setState({ user: profile({ data_scope: 'ALL' }), status: 'authenticated' });

    expect(renderHook(() => usePermission()).result.current.dataScope).toBe('ALL');
  });

  it('shows a button to whoever holds its permission, and to nobody else', () => {
    useAuthStore.setState({
      user: profile({ permissions: ['system:user:create'] }),
      status: 'authenticated',
    });
    const allowed = renderWithProviders(<Can code="system:user:create">新建用户</Can>);
    const refused = renderWithProviders(<Can code="system:user:delete">删除用户</Can>);

    expect(allowed.getByText('新建用户')).toBeInTheDocument();
    expect(refused.queryByText('删除用户')).not.toBeInTheDocument();
  });
});

describe('where a sign-in sends people', () => {
  it.each([
    ['?from=%2Fsystem%2Fusers%3Fpage%3D2', '/system/users?page=2'],
    ['?from=%2Faccount%2Fprofile', '/account/profile'],
  ])('sends them where they were going (%s)', (search, expected) => {
    expect(destinationFrom(search)).toBe(expected);
  });

  it.each([
    ['an address of another site', '?from=https%3A%2F%2Fevil.example%2F'],
    ['a protocol-relative address', '?from=%2F%2Fevil.example'],
    ['a backslash, which browsers read as a second slash', '?from=%2F%5Cevil.example'],
    ['the sign-in page itself', '?from=%2Flogin'],
    ['the sign-up page itself', '?from=%2Fregister%3Ffrom%3Dx'],
    ['nothing at all', ''],
    ['a path without a leading slash', '?from=system%2Fusers'],
  ])('sends them home for %s', (_case, search) => {
    expect(destinationFrom(search)).toBe('/home');
  });

  it('tells an address of this site from any other', () => {
    expect(isInsideTheSite('/system/users')).toBe(true);
    expect(isInsideTheSite('//evil.example')).toBe(false);
    expect(isInsideTheSite('/\\evil.example')).toBe(false);
    expect(isInsideTheSite('/has a space')).toBe(false);
    expect(isInsideTheSite('')).toBe(false);
  });
});
