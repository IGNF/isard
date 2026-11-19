/** The numbers the measuring scripts print (perf, profile, the visual tests): intervals, percentiles, sizes, times */

/** The value at `p` (0 to 1) of values sorted ascending; undefined when there is none */
export const percentile = (sorted: number[], p: number): number | undefined =>
  sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))];

/** The intervals between successive times (ms), sorted ascending */
export const gaps = (times: number[]): number[] =>
  times
    .slice(1)
    .map((t, i) => t - (times[i] ?? t))
    .sort((a, b) => a - b);

export const sum = (values: number[]): number => values.reduce((a, b) => a + b, 0);

/** The middle value (the mean of the two middle ones for an even count); undefined when there is none */
export const median = (values: number[]): number | undefined => {
  const sorted = [...values].sort((a, b) => a - b);
  const half = Math.floor(sorted.length / 2);
  const [low, high] = [sorted[half - 1], sorted[half]];

  return sorted.length % 2 || low === undefined || high === undefined ? high : (low + high) / 2;
};

export const mean = (values: number[]): number => (values.length ? sum(values) / values.length : 0);

/** Bytes as megabytes (10⁶ bytes) */
export const megabytes = (bytes: number, digits = 1): string => `${(bytes / 1e6).toFixed(digits)} MB`;

/** Seconds as `42 s`, or `3 min 05 s` past a minute */
export const duration = (seconds: number): string => {
  const whole = Math.round(seconds);

  return whole >= 60 ? `${Math.floor(whole / 60)} min ${String(whole % 60).padStart(2, '0')} s` : `${whole} s`;
};
