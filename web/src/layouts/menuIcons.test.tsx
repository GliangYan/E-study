import { render, screen } from '@testing-library/react';

import { describe, expect, it } from 'vitest';

import { DEFAULT_ICON, MENU_ICON_NAMES, iconNamed } from './menuIcons';

describe('the icons of the sidebar', () => {
  // They are hidden from assistive technology, since the name beside each says it.
  const anyIcon = (): HTMLElement => screen.getByRole('img', { hidden: true });

  it('names every icon the seed data uses, and the one the rest fall back to', () => {
    expect(MENU_ICON_NAMES).toEqual(
      expect.arrayContaining([
        DEFAULT_ICON,
        'book',
        'chart',
        'comment',
        'file_text',
        'key',
        'list',
        'online',
        'role',
        'setting',
        'user',
      ]),
    );
  });

  it('draws one for each of its names', () => {
    const withoutAnIcon = MENU_ICON_NAMES.filter((name) => {
      const view = render(iconNamed(name));
      const drawn = screen.queryByRole('img', { hidden: true }) !== null;
      view.unmount();
      return !drawn;
    });

    expect(withoutAnIcon).toEqual([]);
  });

  it('draws the same one for a name it does not know', () => {
    const view = render(iconNamed('no-such-icon'));
    const fallback = anyIcon().className;

    view.unmount();
    render(iconNamed(DEFAULT_ICON));
    expect(anyIcon().className).toBe(fallback);
  });

  it('draws nothing for a blank name, rather than a guess', () => {
    const view = render(iconNamed(''));

    expect(view.container.querySelector('[role="img"]')).toBeNull();
  });
});
