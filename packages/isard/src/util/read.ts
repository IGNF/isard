/** Reading a response's body within a limit */

/** A response's body if it holds no more than `limit` bytes, read no further than that; undefined past it (its
 * reading stopped) */
export const readAtMost = async (response: Response, limit: number): Promise<Uint8Array | undefined> => {
  const reader = response.body?.getReader();

  if (!reader) return new Uint8Array(await response.arrayBuffer());

  const chunks: Uint8Array[] = [];
  let length = 0;

  for (;;) {
    const { done, value } = await reader.read();

    if (done) break;
    length += value.length;
    if (length > limit) {
      await reader.cancel();

      return undefined;
    }
    chunks.push(value);
  }

  const bytes = new Uint8Array(length);

  chunks.reduce((at, chunk) => {
    bytes.set(chunk, at);

    return at + chunk.length;
  }, 0);

  return bytes;
};
