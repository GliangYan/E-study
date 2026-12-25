import { useMutation, useQueryClient } from '@tanstack/react-query';
import { App } from 'antd';
import { useNavigate } from 'react-router';

import { patchMine } from '@/shared/api/vocab';

// The study endpoint reads the account's current dictionary. Wait for a switch
// to succeed before letting the study page open its task.
export function useStudyDictionary(onError: (error: unknown) => void) {
  const { message } = App.useApp();
  const cache = useQueryClient();
  const navigate = useNavigate();
  return useMutation({
    mutationFn: async ({ id, current }: { id: string; current: boolean }) =>
      current ? null : patchMine(id, { make_current: true }),
    onSuccess: (kept) => {
      if (kept) message.success(`已把《${kept.name}》设为当前词典。`);
      void cache.invalidateQueries({ queryKey: ['vocab'], refetchType: 'none' });
      void navigate('/vocab/study');
    },
    onError,
  });
}
