import type { FormInstance } from 'antd';

import { fieldProblemOf } from '@/shared/api/envelope';

/**
 * Puts the backend's objection to a field on that field, where the person
 * looks when they correct it. Says whether it did: what the backend objected
 * to is not always a field, and that is for the whole form to hear.
 *
 * Forms name their fields as the backend does, so the name needs no translating.
 */
export function showRefusalOn(form: FormInstance, error: unknown): boolean {
  const problem = fieldProblemOf(error);
  if (!problem) return false;
  form.setFields([{ name: problem.field, errors: [problem.message] }]);
  return true;
}
