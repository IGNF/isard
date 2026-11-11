/** NITF 2.1 files written for the tests and the examples' data: uncompressed images (one band through look-up tables,
 * or RGB by pixel), JPEG blocks, and CADRG-like frames (vector quantization, their RPF sections) */

/** An image to write */
export interface NitfImageSpec {
  rows: number;
  columns: number;
  blocksPerRow: number;
  blocksPerColumn: number;
  blockWidth: number;
  blockHeight: number;
  /** `'MONO'`, `'RGB'`, `'RGB/LUT'` */
  representation: string;
  compression: 'NC' | 'NM' | 'C3' | 'C4';
  bands: number;
  /** Look-up tables of the first band (red, green, blue, or grey) */
  luts?: Uint8Array[];
  /** Top left, top right, bottom right, bottom left (longitude, latitude), written as IGEOLO `D` */
  corners: [number, number][];
  /** The image data after the subheader: the blocks as they go (by pixel), or for `NM` a mask table first */
  data: Uint8Array;
  /** A CADRG frame: the offset in `data` of its RPF location section (`rpfFrame`), whose records the file's offsets
   * are written into */
  rpfLocation?: number;
}

const pad = (value: string | number, length: number, fill = ' ') =>
  (typeof value === 'number' ? String(value).padStart(length, '0') : value.padEnd(length, fill)).slice(0, length);
const bytesOf = (text: string) => Uint8Array.from(text, (c) => c.charCodeAt(0));
const join = (parts: Uint8Array[]) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;

  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }

  return out;
};

/** A decimal IGEOLO coordinate: latitude then longitude */
const geolo = ([lon, lat]: [number, number]) =>
  `${(lat >= 0 ? '+' : '-') + Math.abs(lat).toFixed(3).padStart(6, '0')}${(lon >= 0 ? '+' : '-') + Math.abs(lon).toFixed(3).padStart(7, '0')}`;

/** An image subheader */
const subheader = (image: NitfImageSpec): Uint8Array => {
  const luts = image.luts ?? [];
  // A band's representation: its look-up tables', red, green and blue's, or grey
  const representation = (i: number) => {
    if (i === 0 && luts.length) return 'LU';

    return image.bands === 3 ? ('RGB'[i] ?? 'M') : 'M';
  };
  const band = (i: number) =>
    pad(representation(i), 2) +
    pad('', 6) +
    'N' +
    pad('', 3) +
    String(i === 0 ? luts.length : 0) +
    (i === 0 && luts.length ? pad(luts[0]?.length ?? 0, 5) + luts.map((l) => String.fromCharCode(...l)).join('') : '');

  return bytesOf(
    pad('IM', 2) +
      pad('', 331) +
      pad(image.rows, 8) +
      pad(image.columns, 8) +
      pad('INT', 3) +
      pad(image.representation, 8) +
      pad('VIS', 8) +
      pad(8, 2) +
      'R' +
      'D' +
      image.corners.map(geolo).join('') +
      '0' +
      image.compression +
      (image.compression === 'NC' || image.compression === 'NM' ? '' : pad('', 4)) +
      String(image.bands) +
      Array.from({ length: image.bands }, (_, i) => band(i)).join('') +
      '0' +
      (image.bands === 3 ? 'P' : 'B') +
      pad(image.blocksPerRow, 4) +
      pad(image.blocksPerColumn, 4) +
      pad(image.blockWidth, 4) +
      pad(image.blockHeight, 4) +
      pad(8, 2) +
      pad(1, 3) +
      pad(0, 3) +
      pad(0, 10) +
      pad('1.0', 4) +
      pad(0, 5) +
      pad(0, 5),
  );
};

/** A NITF 2.1 file of `images`, an RPFHDR extension pointing at the RPF location section of the one that has one */
export const nitf = (images: NitfImageSpec[]): Uint8Array => {
  const subheaders = images.map(subheader);
  const framed = images.findIndex((image) => image.rpfLocation !== undefined);
  const tre = framed >= 0 ? 11 + 48 : 0;
  const headerLength = 363 + 16 * images.length + 3 + 3 + 3 + 3 + 3 + 5 + 5 + (tre ? 3 + tre : 0);
  const dataAt = images.map(
    (_, i) =>
      headerLength +
      images.slice(0, i).reduce((n, image, j) => n + (subheaders[j]?.length ?? 0) + image.data.length, 0) +
      (subheaders[i]?.length ?? 0),
  );
  const fileLength =
    headerLength + images.reduce((n, image, i) => n + (subheaders[i]?.length ?? 0) + image.data.length, 0);
  const rpfhdr = new Uint8Array(48);
  const frame = images[framed];

  if (frame?.rpfLocation !== undefined) {
    const base = dataAt[framed] ?? 0;
    const v = new DataView(frame.data.buffer, frame.data.byteOffset);
    const location = frame.rpfLocation;

    new DataView(rpfhdr.buffer).setUint32(44, base + location);
    // Its components' offsets in the file
    for (let i = 0; i < v.getUint16(location + 6); i += 1) {
      const at = location + v.getUint32(location + 2) + i * v.getUint16(location + 8) + 6;

      v.setUint32(at, base + v.getUint32(at));
    }
  }

  const header = join([
    bytesOf(
      'NITF02.10' +
        '03' +
        pad('BF01', 4) +
        pad('', 10) +
        pad(0, 14) +
        pad('', 80) +
        'U' +
        pad('', 166) +
        '00000' +
        '00000' +
        '0' +
        '000' +
        pad('', 42) +
        pad(fileLength, 12) +
        pad(headerLength, 6) +
        pad(images.length, 3) +
        images.map((image, i) => pad(subheaders[i]?.length ?? 0, 6) + pad(image.data.length, 10)).join('') +
        '000000000000000' +
        pad(0, 5) +
        (tre ? pad(3 + tre, 5) + '000RPFHDR' + pad(48, 5) : pad(0, 5)),
    ),
    tre ? rpfhdr : new Uint8Array(),
  ]);

  return join([header, ...images.flatMap((image, i) => [subheaders[i] ?? new Uint8Array(), image.data])]);
};

/** A CADRG-like frame's image data: its RPF sections (location, coverage, compression tables, image description), then
 * its subframes of 12-bit codes; `codes(subframe, row, column)` each code, `tables[t][code]` a kernel row's 4 values.
 * Returns the data and the offset of its location section within it */
export const rpfFrame = (
  corners: { nw: [number, number]; ne: [number, number]; se: [number, number]; sw: [number, number] },
  tables: Uint8Array[],
  subframes: number,
  codes: (subframe: number, row: number, column: number) => number,
  missing: readonly number[] = [],
): { data: Uint8Array; location: number } => {
  // Location section: 14 bytes of header, then 4 records of 10 bytes
  const location = 0;
  const coverage = 14 + 4 * 10;
  const lookup = coverage + 96;
  const lookupHeader = 6;
  const records = 4 * 14;
  const tableBytes = tables.map((t) => t.length);
  const description = lookup + lookupHeader + records + tableBytes.reduce((a, b) => a + b, 0);
  const maskTable = 28;
  const descriptionBytes = maskTable + 6 + 4 * subframes;
  const spatial = description + descriptionBytes;
  const present = Array.from({ length: subframes }, (_, i) => i).filter((i) => !missing.includes(i));
  const out = new Uint8Array(spatial + present.length * 6144);
  const v = new DataView(out.buffer);

  v.setUint16(location, 14);
  v.setUint32(location + 2, 14);
  v.setUint16(location + 6, 4);
  v.setUint16(location + 8, 10);
  [
    [130, 96, coverage],
    [132, 0, lookup],
    [136, descriptionBytes, description],
    [140, present.length * 6144, spatial],
  ].forEach(([id = 0, length = 0, at = 0], i) => {
    v.setUint16(14 + 10 * i, id);
    v.setUint32(14 + 10 * i + 2, length);
    v.setUint32(14 + 10 * i + 6, at);
  });
  [corners.nw, corners.sw, corners.ne, corners.se].forEach(([lon, lat], i) => {
    v.setFloat64(coverage + 16 * i, lat);
    v.setFloat64(coverage + 16 * i + 8, lon);
  });
  v.setUint32(lookup, lookupHeader);
  v.setUint16(lookup + 4, 14);

  let tableAt = lookupHeader + records;

  tables.forEach((table, t) => {
    const r = lookup + lookupHeader + 14 * t;

    v.setUint16(r, t);
    v.setUint32(r + 2, table.length / 4);
    v.setUint16(r + 6, 4);
    v.setUint16(r + 8, 8);
    v.setUint32(r + 10, tableAt);
    out.set(table, lookup + tableAt);
    tableAt += table.length;
  });
  v.setUint16(description, 1);
  v.setUint16(description + 8, Math.sqrt(subframes));
  v.setUint16(description + 10, Math.sqrt(subframes));
  v.setUint32(description + 12, 256);
  v.setUint32(description + 16, 256);
  v.setUint32(description + 20, maskTable);
  v.setUint32(description + 24, 0xffffffff);
  v.setUint16(description + maskTable, 4);
  v.setUint16(description + maskTable + 2, 0);
  v.setUint16(description + maskTable + 4, 0);
  for (let s = 0; s < subframes; s += 1) {
    const slot = present.indexOf(s);

    v.setUint32(description + maskTable + 6 + 4 * s, slot < 0 ? 0xffffffff : slot * 6144);
    if (slot < 0) continue;
    for (let row = 0; row < 64; row += 1) {
      for (let k = 0; k < 64; k += 2) {
        const [a, b] = [codes(s, row, k), codes(s, row, k + 1)];
        const at = spatial + slot * 6144 + row * 96 + (k / 2) * 3;

        out[at] = a >> 4;
        out[at + 1] = ((a & 0x0f) << 4) | (b >> 8);
        out[at + 2] = b & 0xff;
      }
    }
  }

  return { data: out, location };
};
