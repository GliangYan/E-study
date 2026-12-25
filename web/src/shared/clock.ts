import dayjs from 'dayjs';

/**
 * Now, as a page that speaks of "today" reads it — which month the calendar
 * opens on, which day it frames, what day the home page names. A thing
 * apart from the pages, so that a test can say what day it is.
 */
export function now() {
  return dayjs();
}
