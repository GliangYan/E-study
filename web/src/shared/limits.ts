/**
 * What the backend accepts (`shared/rules.rs` and the domain modules on that
 * side), so that a form never lets somebody type more than can be sent, and
 * says the shortest a password may be before asking.
 *
 * The rest of the rules — which characters a username has, which passwords
 * are too common — stay on the backend alone: one place decides, and it tells
 * the field what it objected to. A role's code is the one exception: it is
 * typed once and never changed, so its whole shape is said before it is sent.
 */
export const USERNAME_MAX_LENGTH = 32;
export const DISPLAY_NAME_MAX_LENGTH = 64;
export const EMAIL_MAX_LENGTH = 254;
export const PASSWORD_MIN_LENGTH = 8;
export const PASSWORD_MAX_LENGTH = 64;

/** The backend's rules for a password, as far as they can be said in one line under a field. */
export const PASSWORD_HINT = '至少 8 位，要有字母，也要有数字、符号或空格';

/** What a form says about a password that is shorter than the backend would take. */
export function passwordTooShort(label: string): string {
  return `${label}至少 ${PASSWORD_MIN_LENGTH} 位`;
}

export const ROLE_NAME_MAX_LENGTH = 32;
export const ROLE_CODE_MIN_LENGTH = 3;
export const ROLE_CODE_MAX_LENGTH = 32;
export const ROLE_DESCRIPTION_MAX_LENGTH = 255;

/** A role code as the backend takes it (`role/domain.rs`). */
export const ROLE_CODE_PATTERN = /^[a-z][a-z0-9_]*$/;

/** The rule for a role code, as far as it can be said in one line under the field. */
export const ROLE_CODE_HINT = '3 到 32 位，以小写字母开头，只含小写字母、数字和下划线';

/** What a form says about a role code that is shorter than the backend would take. */
export function roleCodeTooShort(label: string): string {
  return `${label}至少 ${ROLE_CODE_MIN_LENGTH} 位`;
}

export const PERMISSION_NAME_MAX_LENGTH = 32;
export const PERMISSION_CODE_MAX_LENGTH = 64;
export const PERMISSION_PATH_MAX_LENGTH = 128;
export const PERMISSION_ICON_MAX_LENGTH = 32;

/** A permission code as the backend takes it (`permission/domain.rs`): `模块:资源:动作`, three parts. */
export const PERMISSION_CODE_PATTERN = /^[a-z][a-z0-9_]*(?::[a-z][a-z0-9_]*){2}$/;

/** The rule for a permission code, as far as it can be said in one line under the field. */
export const PERMISSION_CODE_HINT = '模块:资源:动作，各段以小写字母开头';

export const DICTIONARY_NAME_MAX_LENGTH = 40;
export const DICTIONARY_DESCRIPTION_MAX_LENGTH = 200;
/** How many words a dictionary made here may hold (`vocab/domain.rs` on that side). */
export const DICTIONARY_WORDS_MOST = 2000;
export const DICTIONARY_WORD_MAX_LENGTH = 40;

/** How many new words a day a dictionary of mine may be set to. */
export const DAILY_GOAL_LEAST = 1;
export const DAILY_GOAL_MOST = 100;
/** What a form says of a daily goal the backend would not take, as the backend says it. */
export const DAILY_GOAL_HINT = '每天学几个新词：1 到 100';

/** The backend's rule for the route of a page, in the backend's own words. */
export const PERMISSION_PATH_RULE = '菜单的路由须以 / 开头';
