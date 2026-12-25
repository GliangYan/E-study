/**
 * What every query is given in the application: an answer is kept fresh for
 * half a minute, a failure is tried once more, and coming back to the window
 * asks for nothing. Kept apart from the providers — and open — for the tests
 * that are about an answer being kept fresh.
 */
export const QUERY_DEFAULTS = {
  queries: {
    staleTime: 30_000,
    retry: 1,
    refetchOnWindowFocus: false,
  },
};
