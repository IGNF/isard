/** NITF 2.1: images' subheaders and corners, uncompressed blocks, JPEG blocks' bounds, CADRG-like VQ frames */
import { describe, expect, test } from 'bun:test';
import { blockPixels, jpegBlock, type NitfFile, type NitfImage, parseNitf } from '../../src/cartography/nitf.ts';
import { nitfGrid } from '../../src/cartography/nitflayer.ts';
import { nitf, rpfFrame } from './nitf-writer.ts';

const CORNERS: [number, number][] = [
  [6.5, 45.5],
  [6.6, 45.5],
  [6.6, 45.4],
  [6.5, 45.4],
];

/** The one image of a file */
const only = (file: NitfFile): NitfImage => {
  const [image] = file.images;

  if (!image) throw new Error('no image');

  return image;
};

describe('NITF', () => {
  test('an RGB image by pixel: its size, blocks and corners; its pixels', () => {
    // 2 × 2 blocks of 2 × 2 pixels; each pixel (r, g, b) = (block, x, y)
    const data = Uint8Array.from({ length: 4 * 4 * 3 }, (_, i) => {
      const [block, pixel, band] = [Math.floor(i / 12), Math.floor((i % 12) / 3), i % 3];

      return [block * 10, (pixel % 2) * 100, Math.floor(pixel / 2) * 100][band] ?? 0;
    });
    const file = parseNitf(
      nitf([
        {
          rows: 4,
          columns: 4,
          blocksPerRow: 2,
          blocksPerColumn: 2,
          blockWidth: 2,
          blockHeight: 2,
          representation: 'RGB',
          compression: 'NC',
          bands: 3,
          corners: CORNERS,
          data,
        },
      ]),
    );
    const image = only(file);

    expect(file.version).toBe('02.10');
    expect(image).toMatchObject({ rows: 4, columns: 4, blocksPerRow: 2, bands: 3, compression: 'NC', mode: 'P' });
    expect(image.corners?.map((c) => [...c])).toEqual(CORNERS);
    expect(Array.from(blockPixels(nitf_(data), image, 3).subarray(0, 8))).toEqual([30, 0, 0, 255, 30, 100, 0, 255]);
  });

  test('one band through its look-up tables; a masked image without some blocks', () => {
    const luts = [Uint8Array.of(0, 255), Uint8Array.of(0, 128), Uint8Array.of(0, 0)];
    // NM: its mask table (IMDATOFF 10 + 4 records, BMRLNTH 4), then the one block present
    const mask = new DataView(new ArrayBuffer(10 + 8));

    mask.setUint32(0, 18);
    mask.setUint16(4, 4);
    mask.setUint32(10, 0);
    mask.setUint32(14, 0xffffffff);

    const data = new Uint8Array([...new Uint8Array(mask.buffer), 1, 0, 0, 1]);
    const bytes = nitf([
      {
        rows: 2,
        columns: 4,
        blocksPerRow: 2,
        blocksPerColumn: 1,
        blockWidth: 2,
        blockHeight: 2,
        representation: 'RGB/LUT',
        compression: 'NM',
        bands: 1,
        luts,
        corners: CORNERS,
        data,
      },
    ]);
    const image = only(parseNitf(bytes));

    expect(image.luts).toHaveLength(3);
    expect(image.blockOffsets[1]).toBeUndefined();
    expect(Array.from(blockPixels(bytes, image, 0).subarray(0, 8))).toEqual([255, 128, 0, 255, 0, 0, 0, 255]);
    // The missing block transparent
    expect(blockPixels(bytes, image, 1).every((v) => v === 0)).toBe(true);
  });

  test('JPEG blocks: each from its start of image to its end', () => {
    const block = (n: number) => [0xff, 0xd8, n, 0xff, 0x00, n, 0xff, 0xd9];
    const bytes = nitf([
      {
        rows: 8,
        columns: 16,
        blocksPerRow: 2,
        blocksPerColumn: 1,
        blockWidth: 8,
        blockHeight: 8,
        representation: 'RGB',
        compression: 'C3',
        bands: 3,
        corners: CORNERS,
        data: Uint8Array.from([...block(1), ...block(2)]),
      },
    ]);
    const image = only(parseNitf(bytes));

    expect(Array.from(jpegBlock(bytes, image, 1) ?? [])).toEqual(block(2));
  });

  test('a CADRG frame: its RPF sections found by RPFHDR, its corners, its codes into kernels into colors', () => {
    // Four compression tables of 2 codes: code 0 a kernel all 0, code 1 its row t all t + 1
    const tables = [0, 1, 2, 3].map((t) => Uint8Array.of(0, 0, 0, 0, t + 1, t + 1, t + 1, t + 1));
    const luts = [Uint8Array.of(0, 10, 20, 30, 40), Uint8Array.of(0, 11, 21, 31, 41), Uint8Array.of(0, 12, 22, 32, 42)];
    const frame = rpfFrame(
      { nw: [6.5, 45.5], ne: [6.6, 45.5], se: [6.6, 45.4], sw: [6.5, 45.4] },
      tables,
      36,
      // Subframe 7: code 1 on its first row of codes, else 0
      (s, row) => (s === 7 && row === 0 ? 1 : 0),
      [35],
    );
    const spec = {
      rows: 1536,
      columns: 1536,
      blocksPerRow: 6,
      blocksPerColumn: 6,
      blockWidth: 256,
      blockHeight: 256,
      representation: 'RGB/LUT',
      compression: 'C4' as const,
      bands: 1,
      luts,
      corners: CORNERS,
      data: frame.data,
      rpfLocation: frame.location,
    };
    const bytes = nitf([spec]);
    const image = only(parseNitf(bytes));

    expect(image.rpf?.tables).toHaveLength(4);
    expect(image.corners?.map((c) => [...c])).toEqual([
      [6.5, 45.5],
      [6.6, 45.5],
      [6.6, 45.4],
      [6.5, 45.4],
    ]);
    expect(image.blockOffsets[35]).toBeUndefined();

    const pixels = blockPixels(bytes, image, 7);
    const at = (x: number, y: number) => Array.from(pixels.subarray(4 * (y * 256 + x), 4 * (y * 256 + x) + 4));

    // Rows 0 to 3 from tables 0 to 3: colors 1 to 4; row 4 code 0
    expect([at(0, 0), at(5, 1), at(255, 3), at(0, 4)]).toEqual([
      [10, 11, 12, 255],
      [20, 21, 22, 255],
      [40, 41, 42, 255],
      [0, 0, 0, 255],
    ]);
  });
});

/** The file of a test's data (its blocks' offsets are into the file's bytes) */
const nitf_ = (data: Uint8Array) =>
  nitf([
    {
      rows: 4,
      columns: 4,
      blocksPerRow: 2,
      blocksPerColumn: 2,
      blockWidth: 2,
      blockHeight: 2,
      representation: 'RGB',
      compression: 'NC',
      bands: 3,
      corners: CORNERS,
      data,
    },
  ]);

describe('NITF on the map', () => {
  test("an image's grid: its pixels to its corners and back, a level a halving", () => {
    const grid = nitfGrid({
      rows: 1536,
      columns: 2048,
      corners: [
        [6.5, 45.5],
        [6.62, 45.51],
        [6.61, 45.4],
        [6.49, 45.41],
      ],
    } as NitfImage);
    const crs = grid?.crs;

    if (!crs || typeof crs === 'string') throw new Error('no grid');
    expect(crs.inverse([0, 0])).toEqual([6.5, 45.5]);
    expect(crs.inverse([2048, -1536])).toEqual([6.61, 45.4]);

    const [x = 0, y = 0] = crs.forward([6.555, 45.455]);
    const [lon = 0, lat = 0] = crs.inverse([x, y]);

    expect(lon).toBeCloseTo(6.555, 9);
    expect(lat).toBeCloseTo(45.455, 9);
    expect(grid.matrices?.map((m) => [m.resolution, m.matrixWidth, m.matrixHeight])).toEqual([
      [1, 8, 6],
      [2, 4, 3],
      [4, 2, 2],
      [8, 1, 1],
    ]);
  });
});
