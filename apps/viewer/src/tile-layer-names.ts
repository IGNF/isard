/** The names of a vector tile's layers (protobuf: field 3, a layer; its field 1, the name): the package reads the
 * layers a style names, and has none that lists them */
export const tileLayerNames = (bytes: Uint8Array): string[] => {
  const names: string[] = [];
  let pos = 0;
  const varint = () => {
    let value = 0;
    let scale = 1;

    for (;;) {
      const b = bytes[pos++];

      if (b === undefined) throw new Error('truncated');
      value += (b & 0x7f) * scale;
      if (b < 0x80) return value;
      scale *= 128;
    }
  };
  const skip = (wire: number) => {
    if (wire === 0) varint();
    else if (wire === 1) pos += 8;
    // The length read first: it moves `pos`
    else if (wire === 2) pos = varint() + pos;
    else if (wire === 5) pos += 4;
    else throw new Error(`wire type ${wire}`);
  };

  while (pos < bytes.length) {
    const key = varint();

    if (key >> 3 === 3 && (key & 7) === 2) {
      const end = varint() + pos;

      while (pos < end) {
        const k = varint();

        if (k >> 3 === 1 && (k & 7) === 2) {
          const length = varint();

          names.push(new TextDecoder().decode(bytes.subarray(pos, pos + length)));
          pos += length;
        } else skip(k & 7);
      }
      pos = end;
    } else skip(key & 7);
  }

  return names;
};
