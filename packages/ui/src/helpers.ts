/** What several widgets use. */

/** Radians of a degree */
export const RAD = Math.PI / 180;

/** The entries of an object whose value is defined (`exactOptionalPropertyTypes`) */
export const defined = <T extends object>(object: T): { [K in keyof T]?: Exclude<T[K], undefined> } =>
  Object.fromEntries(Object.entries(object).filter(([, value]) => value !== undefined)) as {
    [K in keyof T]?: Exclude<T[K], undefined>;
  };
