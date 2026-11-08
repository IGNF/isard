/**
 * The files of a zip archive (a Shapefile's parts downloaded together), stored or deflated, inflated by the browser
 * (`DecompressionStream`): no library.
 */

/** A file of an archive: its name (its folders included) and its bytes, inflated when asked */
export interface ZipEntry {
  name: string;
  bytes(): Promise<Uint8Array>;
}

const inflate = async (bytes: Uint8Array): Promise<Uint8Array> => {
  const stream = new Blob([bytes.slice()]).stream().pipeThrough(new DecompressionStream('deflate-raw'));

  return new Uint8Array(await new Response(stream).arrayBuffer());
};

/** The files of a zip archive, from its central directory (folders left out); throws for what is not one */
export const unzip = (archive: ArrayBuffer): ZipEntry[] => {
  const view = new DataView(archive);
  const decoder = new TextDecoder();
  // The end of the central directory: its signature within the last 64 KB (a comment may follow it)
  let end = -1;

  for (let at = archive.byteLength - 22; at >= Math.max(0, archive.byteLength - 65_557); at -= 1) {
    if (view.getUint32(at, true) === 0x06054b50) {
      end = at;
      break;
    }
  }
  if (end < 0) throw new Error('isard: not a zip archive');

  const count = view.getUint16(end + 10, true);
  const entries: ZipEntry[] = [];
  let at = view.getUint32(end + 16, true);

  for (let i = 0; i < count; i += 1) {
    if (view.getUint32(at, true) !== 0x02014b50) throw new Error('isard: a zip archive cut short');

    const method = view.getUint16(at + 10, true);
    const size = view.getUint32(at + 20, true);
    const nameLength = view.getUint16(at + 28, true);
    const skip = view.getUint16(at + 30, true) + view.getUint16(at + 32, true);
    const local = view.getUint32(at + 42, true);
    const name = decoder.decode(new Uint8Array(archive, at + 46, nameLength));

    at += 46 + nameLength + skip;
    if (name.endsWith('/')) continue;

    // The data past its local header, whose name and extra field may differ in length from the directory's
    const data = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
    const raw = new Uint8Array(archive, data, size);

    entries.push({
      name,
      bytes: () => {
        if (method === 0) return Promise.resolve(raw);
        if (method === 8) return inflate(raw);

        return Promise.reject(new Error(`isard: ${name}: a zip compression other than deflate (${method})`));
      },
    });
  }

  return entries;
};
