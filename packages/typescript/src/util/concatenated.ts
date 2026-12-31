/** Typed arrays of one kind put end to end */
export const concatenated = <T extends { readonly length: number; set(values: T, at: number): void }>(
  Kind: new (length: number) => T,
  parts: readonly T[],
): T => {
  const all = new Kind(parts.reduce((length, part) => length + part.length, 0));

  parts.reduce((at, part) => {
    all.set(part, at);

    return at + part.length;
  }, 0);

  return all;
};
