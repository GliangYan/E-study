import { Button } from 'antd';

import { generatePassword } from '@/shared/generatePassword';
import { PASSWORD_HINT } from '@/shared/limits';

/**
 * What a password has to be, and a way not to have to think one up. For
 * passwords somebody else will change at their first sign-in: the generated
 * one meets the rules by construction.
 */
export function PasswordSuggestion({ onGenerate }: { onGenerate: (password: string) => void }) {
  return (
    <>
      {PASSWORD_HINT}。
      <Button
        type="link"
        size="small"
        className="inline-action"
        onClick={() => onGenerate(generatePassword())}
      >
        随机生成
      </Button>
    </>
  );
}
