/** What the map keeps of a value it was given (its body, its atmosphere, `setSwipe`, `setClipVolume`, `setViewshed`),
 * to give it to a new engine after a GPU loss */

/**
 * A copy of `value` for the map to keep: its own object and its own arrays, one level deep, so that what the caller
 * does later with the object it gave (a list of layers it goes on filling) does not change what the next engine is
 * given. The items of its arrays stay the caller's (the layers themselves, the observers of a list). A value that is
 * no plain object or array is kept as it is.
 */
export const keptCopy = <T>(value: T): T => {
  const copyOf = (part: unknown): unknown => (Array.isArray(part) ? [...part] : part);

  if (Array.isArray(value)) return copyOf(value) as T;
  if (typeof value !== 'object' || value === null || Object.getPrototypeOf(value) !== Object.prototype) return value;

  // The same keys with the same values, the arrays copied: still a `T`, which TypeScript cannot follow through entries
  return Object.fromEntries(Object.entries(value).map(([key, part]) => [key, copyOf(part)])) as T;
};
