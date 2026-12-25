/**
 * What the logs say, read as what it stands for. The backend writes a module,
 * an action or a reason as a short English name (`role`, `set_permissions`,
 * `wrong_password`): names are what a program matches on, and what a column
 * shows is up to whoever shows it.
 *
 * Only what this build knows is translated. A name that is not known — one a
 * later module writes — is shown as it is, rather than left blank.
 */

const MODULE_NAMES: Record<string, string> = {
  user: '用户',
  role: '角色',
  permission: '权限',
  online: '在线会话',
};

const ACTION_NAMES: Record<string, string> = {
  create: '新建',
  update: '编辑',
  delete: '删除',
  set_permissions: '分配权限',
  change_roles: '分配角色',
  reset_password: '重置密码',
  change_status: '启用或停用',
  force_logout: '强制下线',
};

/** Why a login attempt ended as it did (`audit/domain.rs` on that side). */
const REASON_NAMES: Record<string, string> = {
  ok: '成功',
  wrong_password: '密码错误',
  unknown_user: '账号不存在',
  locked: '账号已锁定',
  captcha: '验证码不对',
  disabled: '账号已停用',
  rate_limited: '尝试太频繁',
};

export function moduleNamed(module: string): string {
  return MODULE_NAMES[module] ?? module;
}

export function actionNamed(action: string): string {
  return ACTION_NAMES[action] ?? action;
}

export function reasonNamed(reason: string): string {
  return REASON_NAMES[reason] ?? reason;
}
