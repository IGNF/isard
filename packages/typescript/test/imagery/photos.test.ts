import { describe, expect, test } from 'bun:test';
import type { ModelLayer, ModelOptions } from '../../src/city/models.api.ts';
import { panoramaxPhoto, pictureOf } from '../../src/imagery/panoramax.ts';
import { addPhoto, imageSize, photoMesh, photoModel } from '../../src/imagery/photos.ts';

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
  test("an image's size from its JPEG or PNG header", () => {
    const png = new Uint8Array(24);
    const view = new DataView(png.buffer);

    view.setUint32(0, 0x89504e47);
    view.setUint32(16, 640);
    view.setUint32(20, 480);
    expect(imageSize(jpeg(4096, 2160))).toEqual([4096, 2160]);
    expect(imageSize(png)).toEqual([640, 480]);
    expect(imageSize(new Uint8Array([1, 2, 3, 4]))).toBeUndefined();
  });

  test('a flat photo on a frame across its field of view, its left at +x, its top up', () => {
    const { positions, uvs, indices } = photoMesh({ fov: 90, distance: 10, height: 2 }, 2);

    // Top left, top right, bottom left, bottom right: 10 m either side, 5 m above and below the camera
    expect(positions.map((v) => Math.round(v * 1000) / 1000)).toEqual([10, 7, 10, -10, 7, 10, 10, -3, 10, -10, -3, 10]);
    expect(uvs).toEqual([0, 0, 1, 0, 0, 1, 1, 1]);
    expect(indices).toEqual([0, 2, 1, 1, 2, 3]);
  });

  test('a 360° photo on a band round its camera, each pixel at its bearing and its height over the horizon', () => {
    const { positions, uvs } = photoMesh({ projection: 'equirectangular', span: 90, distance: 10, height: 2 }, 2);
    const point = (i: number) => positions.slice(i * 3, i * 3 + 3).map((v) => Math.round(v * 1000) / 1000 + 0);
    // 19 columns of 5° from 45° left to 45° right, 17 rows from 40° up to 40° down: the middle one straight ahead
    const middle = 8 * 19 + 9;

    expect(positions.length / 3).toBe(19 * 17);
    expect(point(middle)).toEqual([0, 2, 10]);
    expect(uvs.slice(middle * 2, middle * 2 + 2)).toEqual([0.5, 0.5]);
    // The top left: 45° left, 40° up
    expect(point(0)).toEqual([7.071, 10.391, 7.071]);
    expect(uvs.slice(0, 2)).toEqual([0.375, 0.5 - 40 / 180]);
  });

  test('a glTF binary of the photo textured by its image, unlit; added where it was taken', async () => {
    const image = jpeg(400, 300);
    const glb = photoModel(image, { fov: 60 });
    const gltf = gltfOf(glb);
    const made: ModelOptions[] = [];

    expect(gltf.images).toEqual([{ bufferView: 3, mimeType: 'image/jpeg' }]);
    expect(gltf.extensionsUsed).toEqual(['KHR_materials_unlit']);
    // The image last in the buffer, whole
    expect(glb.subarray(glb.length - image.length - ((4 - (image.length % 4)) % 4)).subarray(0, image.length)).toEqual(
      image,
    );
    await addPhoto(
      (o) => {
        made.push(o);

        return {} as ModelLayer;
      },
      { data: image, lonLat: [2.33, 48.87], heading: 99 },
    );
    expect(made[0]?.instances).toEqual([{ lonLat: [2.33, 48.87], heading: 99 }]);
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

  test('a photo from its STAC item, its neighbour in its sequence; a 360° one equirectangular', () => {
    const picture = pictureOf(item(95));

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
    expect(pictureOf(item(360))?.projection).toBe('equirectangular');
    expect(pictureOf({ id: 'x' })).toBeUndefined();
    expect(picture && panoramaxPhoto(picture)).toEqual({
      url: 'sd.jpg',
      lonLat: [2.333, 48.87],
      heading: 99,
      projection: 'flat',
      fov: 95,
    });
  });
});
