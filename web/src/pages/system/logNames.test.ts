import { describe, expect, it } from 'vitest';

import { actionNamed, moduleNamed, reasonNamed } from './logNames';

describe('the names of what a log says', () => {
  it('are read as what they stand for, when it is known', () => {
    expect(moduleNamed('user')).toBe('用户');
    expect(moduleNamed('online')).toBe('在线会话');
    expect(actionNamed('set_permissions')).toBe('分配权限');
    expect(actionNamed('force_logout')).toBe('强制下线');
    expect(reasonNamed('wrong_password')).toBe('密码错误');
    expect(reasonNamed('ok')).toBe('成功');
  });

  it('are what was written down, when it is not', () => {
    expect(moduleNamed('practice')).toBe('practice');
    expect(actionNamed('publish')).toBe('publish');
    expect(reasonNamed('something_new')).toBe('something_new');
  });
});
