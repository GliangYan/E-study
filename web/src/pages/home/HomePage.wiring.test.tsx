import type { AxiosAdapter } from 'axios';

import { screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';

import { http } from '@/shared/api/http';
import { vocabOverview } from '@/pages/vocab/fixtures.test-data';
import { profile, vocabMenus } from '@/test/fixtures';
import { renderApp } from '@/test/render';
import { adapterAnswering, adapterPlaying, envelopeOf } from '@/test/axios';

// Nothing in the application is mocked here: only the transport underneath axios.
// The other page tests replace whole API modules, which hides a broken wire
// between a page and the request layer; this test is for that wire.
const originalAdapter = http.raw.defaults.adapter;

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
});

describe('the application, wired to the real request layer', () => {
  it('reaches the readiness probe and shows what it answers', async () => {
    const requested: string[] = [];
    const adapter: AxiosAdapter = adapterPlaying([
      (config) => {
        requested.push(config.url ?? '');
        return {
          config,
          status: 503,
          statusText: '',
          headers: {},
          data: { status: 'degraded', checks: { mysql: 'ok', redis: 'fail' } },
        };
      },
    ]);
    http.raw.defaults.adapter = adapter;

    renderApp('/home');

    expect(await screen.findByText('后端未就绪')).toBeInTheDocument();
    expect(screen.getByText('redis: 不可用')).toBeInTheDocument();
    expect(requested).toEqual(['/readyz']);
  });

  it('shows the failure when nothing answers', async () => {
    http.raw.defaults.adapter = async () => {
      throw new Error('connection refused');
    };

    renderApp('/home');

    expect(await screen.findByText('后端连接异常')).toBeInTheDocument();
  });

  it('asks for today’s numbers, and draws the task from what it is answered', async () => {
    const requested: string[] = [];
    const adapter: AxiosAdapter = adapterAnswering((config) => {
      requested.push(config.url ?? '');
      // The probe answers as it is, in no envelope.
      if (config.url === '/readyz') {
        return {
          config,
          status: 200,
          statusText: '',
          headers: {},
          data: { status: 'ok', checks: { mysql: 'ok', redis: 'ok' } },
        };
      }
      return envelopeOf('OK', 'ok', vocabOverview({ due_review_count: 12 }), 'req-2')(config);
    });
    http.raw.defaults.adapter = adapter;

    renderApp('/home', {
      user: profile({ permissions: ['vocab:study:view'], menus: vocabMenus() }),
    });

    const words = await screen.findByRole('region', { name: '单词 · 大学英语四级' });
    // What is due today is drawn from the answer: a figure, and what is said of it.
    const reviews = within(words).getByText('复习', { selector: 'dt' });
    expect(reviews.nextElementSibling).toHaveTextContent('0 / 12');
    expect([...requested].sort()).toEqual(['/readyz', '/vocab/overview']);
  });
});
