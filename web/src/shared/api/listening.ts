import { useQuery } from '@tanstack/react-query';
import { useAuthStore } from '@/auth/store';
import type { Schema } from './types';
import { http } from './http';

export type Card = Schema<'ListeningCard'>;
export type Listening = Schema<'ListeningSession'>;
export type Move = Schema<'ListeningMove'>;
export type Home = Schema<'ListeningHome'>;
export type Answer = Schema<'ListeningAnswer'>;
export const useAccount = () => useAuthStore((s) => s.user?.id);
export function useListeningHome() {
  const account = useAccount();
  return useQuery({
    queryKey: ['listening', account],
    queryFn: ({ signal }) => http.get<Home>('/listening', { signal }),
    refetchOnMount: 'always',
    gcTime: 0,
  });
}
export const reviewMistakes = (review_of: string, signal: AbortSignal) =>
  http.post<Listening>('/listening/sessions', { review_of }, { signal });
export const request = (id: string, move?: Move) => {
  const url = '/listening/sessions/' + encodeURIComponent(id);
  return move ? http.post<Listening>(url, move) : http.get<Listening>(url);
};

export type Brief = Schema<'ListeningBrief'>;
export const generate = (brief: Brief, signal: AbortSignal) =>
  http.post<Listening>('/listening/generate', brief, { timeout: 210_000, signal });
