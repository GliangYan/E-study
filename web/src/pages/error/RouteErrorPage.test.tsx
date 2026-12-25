import { screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { renderApp } from '@/test/render';

// A page whose rendering throws: the error boundary must catch it.
vi.mock('@/pages/home/HomePage', () => ({
  HomePage: () => {
    throw new Error('boom');
  },
}));

describe('the route error page', () => {
  it('replaces a broken page with a readable one instead of a blank screen', async () => {
    // React reports the caught error through console.error; that noise is expected here.
    vi.spyOn(console, 'error').mockImplementation(() => {});

    renderApp('/home');

    expect(await screen.findByRole('heading', { name: '页面出错了' })).toBeInTheDocument();
    expect(screen.getByText('boom')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '重新加载' })).toBeInTheDocument();
  });
});
