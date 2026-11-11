/**
 * NITF 2.1 (MIL-STD-2500C, STANAG 4545; #267): the images of a file, their blocks decoded into pixels, and where their
 * corners are. Its header (its image segments' lengths), each image subheader (size, blocks, bands and their look-up
 * tables, compression, IGEOLO corners), then the blocks:
 *
 * - uncompressed (`NC`, `NM`): 8-bit samples, one band (grey, or colors through its look-up tables) or three (RGB),
 *   blocks interleaved by pixel (`P`), by block (`B`) or by row (`R`);
 * - JPEG (`C3`, `M3`): each block a JPEG image of its own, decoded by the browser;
 * - vector quantization (`C4`, `M4`): the frames of CADRG maps and CIB images (MIL-PRF-89038, 89041), RPF's sections
 *   found through the `RPFHDR` extension: 6 × 6 subframes of 256 × 256 pixels, each 64 × 64 codes of 12 bits, a code a
 *   4 × 4 kernel of the four compression tables, its values colors of the band's look-up tables. The frame's corners
 *   from its coverage section.
 *
 * Masked images (`NM`, `M3`, `M4`) leave out their blocks marked missing. Read from a whole file's bytes.
 */

/** A corner of an image: longitude and latitude, degrees */
export type NitfCorner = [lon: number, lat: number];

/** An image of the file: what its subheader says, and where its data and blocks are */
export interface NitfImage {
  rows: number;
  columns: number;
  /** Blocks across and down, pixels a block across and down */
  blocksPerRow: number;
  blocksPerColumn: number;
  blockWidth: number;
  blockHeight: number;
  bands: number;
  /** Bits a pixel's sample */
  bitsPerPixel: number;
  /** `'MONO'`, `'RGB'`, `'RGB/LUT'`… */
  representation: string;
  /** `'NC'`, `'NM'`, `'C3'`, `'M3'`, `'C4'`, `'M4'`… */
  compression: string;
  /** `'B'`, `'P'`, `'R'`, `'S'` */
  mode: string;
  /** Corners: top left, top right, bottom right, bottom left (the first row's first and last pixels, then the last
   * row's); undefined without them */
  corners: [NitfCorner, NitfCorner, NitfCorner, NitfCorner] | undefined;
  /** The first band's look-up tables (red, green, blue; grey alone for one), as many entries as its colors */
  luts: Uint8Array[];
  /** Offset of each block's data in the file, undefined for a block missing */
  blockOffsets: (number | undefined)[];
  /** Bytes of the image data, from its first block */
  dataOffset: number;
  dataLength: number;
  /** A CADRG or CIB frame's sections (vector quantization) */
  rpf: RpfFrame | undefined;
}

/** What a CADRG or CIB frame keeps for its decoding */
export interface RpfFrame {
  /** The four compression tables: a code's 4 × 4 kernel, row `t` from table `t`, 4 bytes a code */
  tables: Uint8Array[];
  /** Codes a subframe across (64) and down */
  codesAcross: number;
  codesDown: number;
}

/** What a file holds: its images */
export interface NitfFile {
  version: string;
  images: NitfImage[];
}

const ascii = (bytes: Uint8Array, from: number, length: number) =>
  String.fromCharCode(...bytes.subarray(from, from + length));
const field = (bytes: Uint8Array, from: number, length: number) => ascii(bytes, from, length).trim();
const int = (bytes: Uint8Array, from: number, length: number) => Number.parseInt(ascii(bytes, from, length), 10) || 0;

/** A field reader moving along a header */
class Fields {
  constructor(
    readonly bytes: Uint8Array,
    public at: number,
  ) {}

  text(length: number): string {
    const value = field(this.bytes, this.at, length);

    this.at += length;

    return value;
  }

  number(length: number): number {
    const value = int(this.bytes, this.at, length);

    this.at += length;

    return value;
  }

  skip(length: number): void {
    this.at += length;
  }
}

/** A tagged record extension: its tag, its data's bytes */
interface Tre {
  tag: string;
  at: number;
  length: number;
}

/** The extensions of a header's TRE area from `at`, `length` bytes */
const tresOf = (bytes: Uint8Array, at: number, length: number): Tre[] => {
  const out: Tre[] = [];

  for (let p = at; p + 11 <= at + length; ) {
    const tag = field(bytes, p, 6);
    const size = int(bytes, p + 6, 5);

    out.push({ tag, at: p + 11, length: size });
    p += 11 + size;
  }

  return out;
};

/** Degrees of an IGEOLO coordinate: `ddmmssXdddmmssY` (ICORDS `G`), or `±dd.ddd±ddd.ddd` (`D`) */
const corner = (text: string, decimal: boolean): NitfCorner => {
  if (decimal) return [Number(text.slice(7, 15)), Number(text.slice(0, 7))];

  const dms = (d: string, m: string, s: string, h: string) =>
    (Number(d) + Number(m) / 60 + Number(s) / 3600) * (h === 'S' || h === 'W' ? -1 : 1);

  return [
    dms(text.slice(7, 10), text.slice(10, 12), text.slice(12, 14), text[14] ?? 'E'),
    dms(text.slice(0, 2), text.slice(2, 4), text.slice(4, 6), text[6] ?? 'N'),
  ];
};

/** RPF's numbers: big-endian */
const u16 = (view: DataView, at: number) => view.getUint16(at);
const u32 = (view: DataView, at: number) => view.getUint32(at);

/** RPF component ids */
const COVERAGE = 130;
const LOOKUP = 132;
const IMAGE_DESCRIPTION = 136;
const SPATIAL_DATA = 140;

/** A CADRG or CIB frame's sections, from its location section at `location` (absolute in the file): its corners from
 * its coverage section, its compression tables, its subframes' offsets (missing ones undefined) */
const rpfOf = (
  bytes: Uint8Array,
  location: number,
  image: { blocksPerRow: number; blocksPerColumn: number },
):
  | { frame: RpfFrame; corners: [NitfCorner, NitfCorner, NitfCorner, NitfCorner]; offsets: (number | undefined)[] }
  | undefined => {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tableOffset = u32(view, location + 2);
  const records = u16(view, location + 6);
  const recordLength = u16(view, location + 8);
  const components = new Map<number, number>();

  for (let i = 0; i < records; i += 1) {
    const at = location + tableOffset + i * recordLength;

    components.set(u16(view, at), u32(view, at + 6));
  }

  const coverage = components.get(COVERAGE);
  const lookup = components.get(LOOKUP);
  const description = components.get(IMAGE_DESCRIPTION);
  const spatial = components.get(SPATIAL_DATA);

  if (coverage === undefined || lookup === undefined || description === undefined || spatial === undefined) {
    return undefined;
  }

  const f64 = (at: number) => view.getFloat64(at);
  const [nwLat, nwLon, swLat, swLon, neLat, neLon, seLat, seLon] = Array.from({ length: 8 }, (_, i) =>
    f64(coverage + 8 * i),
  );
  const tablesAt = lookup + u32(view, lookup);
  const tableRecord = u16(view, lookup + 4);
  const tables = Array.from({ length: 4 }, (_, t) => {
    const at = tablesAt + t * tableRecord;
    const count = u32(view, at + 2);
    const values = u16(view, at + 6);

    return bytes.subarray(lookup + u32(view, at + 10), lookup + u32(view, at + 10) + count * values);
  });
  const maskAt = u32(view, description + 20);
  const subframes = image.blocksPerRow * image.blocksPerColumn;
  // 64 rows of 64 codes of 12 bits
  const subframeBytes = (64 * 64 * 3) / 2;
  const offsets = Array.from({ length: subframes }, (_, i): number | undefined => {
    if (maskAt === 0xffffffff) return spatial + i * subframeBytes;

    const mask = description + maskAt;
    // Its record lengths (subframes, transparency), the transparent code's bits and the code, then the offsets
    const sequence = u16(view, mask);
    const code = u16(view, mask + 4);
    const first = mask + 6 + Math.ceil(code / 8);
    const offset = sequence > 0 ? u32(view, first + 4 * i) : i * subframeBytes;

    return offset === 0xffffffff ? undefined : spatial + offset;
  });

  return {
    frame: { tables, codesAcross: 64, codesDown: 64 },
    corners: [
      [nwLon ?? 0, nwLat ?? 0],
      [neLon ?? 0, neLat ?? 0],
      [seLon ?? 0, seLat ?? 0],
      [swLon ?? 0, swLat ?? 0],
    ],
    offsets,
  };
};

/** An image subheader from `at`, its data from `dataAt` (`dataLength` bytes); `rpfLocation`: the file's RPF location
 * section, if it has one */
const imageOf = (
  bytes: Uint8Array,
  at: number,
  dataAt: number,
  dataLength: number,
  rpfLocation?: number,
): NitfImage => {
  const h = new Fields(bytes, at + 333);
  const rows = h.number(8);
  const columns = h.number(8);

  h.skip(3);

  const representation = h.text(8);

  h.skip(8 + 2 + 1);

  const coords = h.text(1);
  const corners =
    coords === 'G' || coords === 'D'
      ? ([0, 1, 2, 3].map((i) => corner(ascii(bytes, h.at + 15 * i, 15), coords === 'D')) as [
          NitfCorner,
          NitfCorner,
          NitfCorner,
          NitfCorner,
        ])
      : undefined;

  if (coords) h.skip(60);
  h.skip(80 * h.number(1));

  const compression = h.text(2);

  if (compression !== 'NC' && compression !== 'NM') h.skip(4);

  let bands = h.number(1);

  if (bands === 0) bands = h.number(5);

  const luts: Uint8Array[][] = [];

  for (let b = 0; b < bands; b += 1) {
    h.skip(2 + 6 + 1 + 3);

    const count = h.number(1);
    const entries = count > 0 ? h.number(5) : 0;

    luts.push(
      Array.from({ length: count }, () => {
        const lut = bytes.subarray(h.at, h.at + entries);

        h.skip(entries);

        return lut;
      }),
    );
  }
  h.skip(1);

  const mode = h.text(1);
  const blocksPerRow = h.number(4);
  const blocksPerColumn = h.number(4);
  const blockWidth = h.number(4) || columns;
  const blockHeight = h.number(4) || rows;
  const bitsPerPixel = h.number(2);
  const blocks = blocksPerRow * blocksPerColumn;
  const image: NitfImage = {
    rows,
    columns,
    blocksPerRow,
    blocksPerColumn,
    blockWidth,
    blockHeight,
    bands,
    bitsPerPixel,
    representation,
    compression,
    mode,
    corners,
    luts: luts[0] ?? [],
    blockOffsets: [],
    dataOffset: dataAt,
    dataLength,
    rpf: undefined,
  };
  const masked = compression.startsWith('M') || compression === 'NM';
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  // A masked image: its block offsets past its mask table (from the data's start + IMDATOFF)
  const maskOffsets = (): (number | undefined)[] | undefined => {
    if (!masked) return undefined;

    const imdatoff = u32(view, dataAt);
    const bmrlnth = u16(view, dataAt + 4);
    const tpxcdlnth = u16(view, dataAt + 8);

    if (bmrlnth === 0) return undefined;

    const first = dataAt + 10 + Math.ceil(tpxcdlnth / 8);

    return Array.from({ length: blocks }, (_, i) => {
      const offset = u32(view, first + 4 * i);

      return offset === 0xffffffff ? undefined : dataAt + imdatoff + offset;
    });
  };

  if (compression === 'C4' || compression === 'M4') {
    const rpf = rpfLocation === undefined ? undefined : rpfOf(bytes, rpfLocation, image);

    if (rpf) return { ...image, rpf: rpf.frame, corners: rpf.corners, blockOffsets: rpf.offsets };

    return image;
  }
  if (compression === 'C3' || compression === 'M3') {
    const known = maskOffsets();

    if (known) return { ...image, blockOffsets: known };

    // Unmasked: the blocks' JPEG images one after the other, each from its start of image to its end
    const offsets: number[] = [];

    for (let p = dataAt; p < dataAt + dataLength - 1 && offsets.length < blocks; p += 1) {
      if (bytes[p] === 0xff && bytes[p + 1] === 0xd8) {
        offsets.push(p);
        while (p < dataAt + dataLength - 1 && !(bytes[p] === 0xff && bytes[p + 1] === 0xd9)) p += 1;
      }
    }

    return { ...image, blockOffsets: offsets };
  }

  const known = maskOffsets();
  const bytesPerBlock = (blockWidth * blockHeight * bitsPerPixel * (mode === 'S' ? 1 : bands)) / 8;

  return {
    ...image,
    blockOffsets: known ?? Array.from({ length: blocks }, (_, i) => dataAt + i * bytesPerBlock),
  };
};

/** Reads a NITF 2.1 file's images (see the module); throws on bytes that are not one */
export const parseNitf = (bytes: Uint8Array): NitfFile => {
  if (ascii(bytes, 0, 4) !== 'NITF') throw new Error('isard: not a NITF file');

  const version = ascii(bytes, 4, 5);
  const headerLength = int(bytes, 354, 6);
  const count = int(bytes, 360, 3);
  const lengths = Array.from({ length: count }, (_, i) => [int(bytes, 363 + 16 * i, 6), int(bytes, 369 + 16 * i, 10)]);
  // The file header's extensions (after the other segments' lengths): RPFHDR, where a CADRG or CIB frame keeps its
  // location section
  const h = new Fields(bytes, 363 + 16 * count);

  // Graphics (10 bytes of lengths each), reserved, texts (9), data extensions (13), reserved extensions (11)
  h.skip(10 * h.number(3));
  h.skip(3);
  h.skip(9 * h.number(3));
  h.skip(13 * h.number(3));
  h.skip(11 * h.number(3));

  const userLength = h.number(5);

  h.skip(userLength);

  const extendedLength = h.number(5);
  const tres = extendedLength > 3 ? tresOf(bytes, h.at + 3, extendedLength - 3) : [];
  const rpfhdr = tres.find((t) => t.tag === 'RPFHDR');
  const rpfLocation =
    rpfhdr === undefined ? undefined : new DataView(bytes.buffer, bytes.byteOffset).getUint32(rpfhdr.at + 44);
  let at = headerLength;
  const images = lengths.map(([subheader = 0, data = 0]) => {
    const image = imageOf(bytes, at, at + subheader, data, rpfLocation);

    at += subheader + data;

    return image;
  });

  return { version, images };
};

/** A block's pixels as RGBA (`blockWidth` × `blockHeight`), transparent where it is missing; JPEG blocks excepted
 * (`jpegBlock`) */
export const blockPixels = (bytes: Uint8Array, image: NitfImage, index: number): Uint8ClampedArray<ArrayBuffer> => {
  const { blockWidth: w, blockHeight: hgt, bands, luts, mode } = image;
  const out = new Uint8ClampedArray(w * hgt * 4);
  const offset = image.blockOffsets[index];

  if (offset === undefined) return out;

  // A pixel's color from its first band's value through its look-up tables (grey without them)
  const lut = (v: number, p: number) => {
    const [r, g, b] = luts.length >= 3 ? luts : [luts[0], luts[0], luts[0]];

    out[4 * p] = r ? (r[v] ?? 0) : v;
    out[4 * p + 1] = g ? (g[v] ?? 0) : v;
    out[4 * p + 2] = b ? (b[v] ?? 0) : v;
    out[4 * p + 3] = 255;
  };

  if (image.rpf) {
    const { tables } = image.rpf;

    for (let row = 0; row < 64; row += 1) {
      for (let k = 0; k < 64; k += 1) {
        const at = offset + row * 96 + Math.floor(k / 2) * 3;
        const [b0 = 0, b1 = 0, b2 = 0] = [bytes[at], bytes[at + 1], bytes[at + 2]];
        const code = k % 2 === 0 ? (b0 << 4) | (b1 >> 4) : ((b1 & 0x0f) << 8) | b2;

        for (let t = 0; t < 4; t += 1) {
          const kernel = tables[t];

          for (let c = 0; c < 4; c += 1) lut(kernel?.[code * 4 + c] ?? 0, (row * 4 + t) * w + k * 4 + c);
        }
      }
    }

    return out;
  }

  const pixels = w * hgt;

  for (let p = 0; p < pixels; p += 1) {
    if (bands === 1) {
      lut(bytes[offset + p] ?? 0, p);
      continue;
    }

    const sample = (b: number) => {
      if (mode === 'P') return bytes[offset + p * bands + b] ?? 0;
      if (mode === 'R') return bytes[offset + Math.floor(p / w) * w * bands + b * w + (p % w)] ?? 0;

      return bytes[offset + b * pixels + p] ?? 0;
    };

    out[4 * p] = sample(0);
    out[4 * p + 1] = sample(1);
    out[4 * p + 2] = sample(2);
    out[4 * p + 3] = 255;
  }

  return out;
};

/** A JPEG block's bytes (`C3`, `M3`): its image from its start to its end; undefined where it is missing */
export const jpegBlock = (bytes: Uint8Array, image: NitfImage, index: number): Uint8Array | undefined => {
  const offset = image.blockOffsets[index];

  if (offset === undefined) return undefined;

  let end = offset + 2;

  while (end < bytes.length - 1 && !(bytes[end] === 0xff && bytes[end + 1] === 0xd9)) end += 1;

  return bytes.subarray(offset, end + 2);
};
