import { useState } from 'react';
import { useLocation, useNavigate } from 'react-router';

import { addressWith } from '@/shared/ui/listAddress';

import { changesOf, type LogFilters, filtersOf } from './logAddress';

/**
 * What a list of logs is shown with: its address, what the person is
 * choosing in the filters, and the way to ask with what was chosen.
 *
 * The filters say nothing to the list until "查询" is pressed; then the
 * address is what changes, and the list is asked with what the address says.
 */
export function useLogAddress() {
  const { pathname, search } = useLocation();
  const navigate = useNavigate();

  const [draft, setDraft] = useState<LogFilters>(() => filtersOf(search));
  const [draftedFor, setDraftedFor] = useState(search);
  if (draftedFor !== search) {
    setDraftedFor(search);
    setDraft(filtersOf(search));
  }

  const [problem, setProblem] = useState<string | undefined>(undefined);

  /** What the person changes as they change it; an objection goes with what it was about. */
  const choose = (next: LogFilters): void => {
    setDraft(next);
    setProblem(undefined);
  };

  /**
   * Asks with what was chosen. A range that ends before it starts is refused
   * here, in the backend's own words, before the backend is asked.
   */
  const searchWith = (next: LogFilters): void => {
    setDraft(next);
    if (next.from && next.to && next.from.isAfter(next.to)) {
      setProblem('结束时间不能早于开始时间');
      return;
    }
    setProblem(undefined);
    void navigate(`${pathname}${addressWith(search, changesOf(next))}`);
  };

  return { search, draft, choose, searchWith, problem };
}
