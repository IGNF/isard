/** The entries of an object whose value is defined (`exactOptionalPropertyTypes`). The map's package has the same,
 * not public: a widget imports nothing else of it */
export const defined = <T extends object>(object: T): { [K in keyof T]?: Exclude<T[K], undefined> } =>
  Object.fromEntries(Object.entries(object).filter(([, value]) => value !== undefined)) as {
    [K in keyof T]?: Exclude<T[K], undefined>;
  };
