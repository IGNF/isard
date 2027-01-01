import { afterEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { photoModel } from '../../src/generated/imagery/module.ts';
import { panoramaxPhoto, panoramaxPicture } from '../../src/generated/imagery/panoramax.ts';
import { PANORAMAX_API, panoramaxStyle } from '../../src/imagery/panoramax.ts';

const originalFetch = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = originalFetch;
});

/** The header of a JPEG `width` by `height`: its start, an APP0 segment, a start of frame */
const jpeg = (width: number, height: number): Uint8Array<ArrayBuffer> =>
  new Uint8Array([
    0xff,
    0xd8,
    ...[0xff, 0xe0, 0x00, 0x04, 0x00, 0x00],
    ...[0xff, 0xc0, 0x00, 0x11, 0x08, height >> 8, height & 0xff, width >> 8, width & 0xff, 0x03],
    ...new Array(16).fill(0),
  ]);

/** The JSON chunk of a glTF binary */
const gltfOf = (glb: Uint8Array): Record<string, unknown> => {
  const length = new DataView(glb.buffer).getUint32(12, true);

  return JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + length)));
};

describe('photos', () => {
  // The surface and the image's size are isard-layers::imagery::photo's, tested there
  test('a glTF binary of the photo textured by its image, unlit (the imagery module)', () => {
    const image = jpeg(400, 300);
    const glb = photoModel(image, { fov: 60 });
    const gltf = gltfOf(glb);

    expect(gltf.images).toEqual([{ bufferView: 3, mimeType: 'image/jpeg' }]);
    expect(gltf.extensionsUsed).toEqual(['KHR_materials_unlit']);
    // The image last in the buffer, whole
    expect(glb.subarray(glb.length - image.length - ((4 - (image.length % 4)) % 4)).subarray(0, image.length)).toEqual(
      image,
    );
  });
});

describe('Panoramax', () => {
  /** A Panoramax STAC item as its API gives it (the fields read) */
  const item = (fov: number) => ({
    id: 'c65d',
    collection: '905d',
    geometry: { type: 'Point', coordinates: [2.333, 48.87] },
    properties: {
      datetimetz: '2024-11-08T12:50:33+01:00',
      'view:azimuth': 99,
      'pers:interior_orientation': { field_of_view: fov, sensor_array_dimensions: [4096, 2160] },
      'geovisio:producer': 'immergis',
      license: 'etalab-2.0',
    },
    assets: { sd: { href: 'sd.jpg' }, hd: { href: 'hd.jpg' }, thumb: { href: 'thumb.jpg' } },
    links: [{ rel: 'next', href: 'https://panoramax.ign.fr/api/collections/905d/items/f8dd' }],
  });

  /** A photo read from an instance whose search answers `features` */
  const read = async (features: unknown[]) => {
    const asked: string[] = [];

    globalThis.fetch = (async (url: string) => {
      asked.push(url);

      return Response.json({ features });
    }) as unknown as typeof fetch;

    return { picture: await panoramaxPicture('c65d', 'https://p/api'), asked };
  };

  test('a photo from its STAC item, its neighbour in its sequence; a 360° one equirectangular', async () => {
    const { picture, asked } = await read([item(95)]);

    expect(asked).toEqual(['https://p/api/search?ids=c65d']);

    expect(picture).toEqual({
      id: 'c65d',
      sequence: '905d',
      lonLat: [2.333, 48.87],
      date: '2024-11-08T12:50:33+01:00',
      heading: 99,
      projection: 'flat',
      fov: 95,
      aspect: 4096 / 2160,
      images: { sd: 'sd.jpg', hd: 'hd.jpg', thumbnail: 'thumb.jpg' },
      producer: 'immergis',
      license: 'etalab-2.0',
      next: 'f8dd',
    });
    expect((await read([item(360)])).picture.projection).toBe('equirectangular');
    await expect(read([{ id: 'x' }])).rejects.toThrow('no Panoramax photo c65d');
    expect(panoramaxPhoto(picture)).toEqual({
      url: 'sd.jpg',
      lonLat: [2.333, 48.87],
      heading: 99,
      projection: 'flat',
      fov: 95,
    });
  });
});

describe('panoramaxStyle', () => {
  test("defaults to the instance the Rust reads default to, the IGN's", () => {
    const rust = readFileSync(
      join(import.meta.dir, '../../../../crates/domain/layers/src/imagery/panoramax.rs'),
      'utf8',
    );

    expect(rust).toContain(`pub const API: &str = "${PANORAMAX_API}";`);
    expect(panoramaxStyle()).toBe('https://panoramax.ign.fr/api/map/style.json');
    expect(panoramaxStyle('https://p/api')).toBe('https://p/api/map/style.json');
  });
});
