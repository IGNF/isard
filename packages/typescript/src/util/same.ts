/** Whether two values are the same as JSON reads them: the same numbers, strings and booleans, arrays and plain objects
 * of the same values; anything else (a typed array, a function, a class's object) by identity */
export const sameJson = (a: unknown, b: unknown): boolean => {
  if (Object.is(a, b)) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((v, i) => sameJson(v, b[i]));
  if (!isPlain(a) || !isPlain(b)) return false;

  const keys = Object.keys(a);

  return keys.length === Object.keys(b).length && keys.every((key) => key in b && sameJson(a[key], b[key]));
};

/** Whether a value is a plain object, as JSON writes one (not an array, a typed array nor a class's object) */
export const isPlain = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' &&
  value !== null &&
  !Array.isArray(value) &&
  (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null);
