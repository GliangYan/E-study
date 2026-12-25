/**
 * What every page that lists something keeps in its address: which page it
 * is on, how many rows that page holds, and — each page's own — the filters.
 *
 * In the address, and not in the memory of the page: the address can then be
 * reloaded, bookmarked and sent to somebody, and the browser's back and
 * forward go from page to page as they do everywhere else.
 */

/** The names the backend uses for these (`shared/pagination.rs` on that side). */
export const PAGE_PARAM = 'page';
export const PAGE_SIZE_PARAM = 'page_size';
export const DEFAULT_PAGE_SIZE = 20;
/** The most the backend answers for one page. */
export const MAX_PAGE_SIZE = 100;

export interface Paging {
  /** From 1. */
  page: number;
  pageSize: number;
}

/** What a page may change in its address: a value to set, or `null` to take the parameter out. */
export type AddressChanges = Record<string, string | number | null | undefined>;

function wholeNumber(text: string | null): number | null {
  return text !== null && /^\d+$/.test(text) ? Number(text) : null;
}

/** The page the address asks for. What it cannot be read as is what it is when left out. */
export function pagingOf(search: string): Paging {
  const params = new URLSearchParams(search);
  const page = wholeNumber(params.get(PAGE_PARAM));
  const askedSize = wholeNumber(params.get(PAGE_SIZE_PARAM));

  return {
    page: page !== null && page >= 1 ? page : 1,
    pageSize:
      askedSize === null ? DEFAULT_PAGE_SIZE : Math.min(Math.max(askedSize, 1), MAX_PAGE_SIZE),
  };
}

function isLeftOutWhen(name: string, value: string): boolean {
  if (name === PAGE_PARAM) return value === '1';
  return name === PAGE_SIZE_PARAM && value === String(DEFAULT_PAGE_SIZE);
}

/**
 * The query part of the address of a list page — `?…`, or nothing — with
 * `changes` made to it and everything else left as it is.
 *
 * A parameter set to nothing goes, and so does one set to what it is when left
 * out: the address says only what is not the usual. When a filter changes the
 * page goes back to the first, because the list that was being paged through
 * is not there any more.
 */
export function addressWith(search: string, changes: AddressChanges): string {
  const params = new URLSearchParams(search);
  let filterChanged = false;

  for (const [name, value] of Object.entries(changes)) {
    const text = value === null || value === undefined ? '' : String(value);
    if (text === '' || isLeftOutWhen(name, text)) params.delete(name);
    else params.set(name, text);
    if (name !== PAGE_PARAM && name !== PAGE_SIZE_PARAM) filterChanged = true;
  }
  if (filterChanged) params.delete(PAGE_PARAM);

  const query = params.toString();
  return query ? `?${query}` : '';
}
