/**
 * How long a thing took, said as long as it is: seconds while it is short,
 * then minutes, then hours — with what is left over beside it, down to one
 * unit below. For looking at: the numbers the pages add up stay milliseconds.
 */

const SECOND_MS = 1000;

/** How long `ms` is: `45 秒`, `1 分`, `1 分 15 秒`, `3 小时 12 分`. */
export function durationOf(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / SECOND_MS));
  if (seconds < 60) return `${seconds} 秒`;

  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) {
    const rest = seconds % 60;
    return rest === 0 ? `${minutes} 分` : `${minutes} 分 ${rest} 秒`;
  }

  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest === 0 ? `${hours} 小时` : `${hours} 小时 ${rest} 分`;
}
