/** A photo in the scene (`GeoMap.addPhoto`): its file fetched here, its model made by the imagery module */

import type { ModelLayer } from '../generated/city/models.ts';
import { photoModel } from '../generated/imagery/module.ts';
import type { PhotoOptions } from '../generated/types.ts';
import type { GeoMap } from '../map.ts';
import { fetchOk } from '../util/fetch.ts';

/** The bytes of a photo's file */
const photoBytes = async ({ url, data }: PhotoOptions): Promise<Uint8Array> => {
  if (ArrayBuffer.isView(data)) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  if (data) return new Uint8Array(data);
  if (!url) throw new Error('isard: a photo needs a url or data');

  return new Uint8Array(await (await fetchOk(url)).arrayBuffer());
};

/** Adds a photo as a model standing where it was taken */
export const addPhoto = async (map: Pick<GeoMap, 'addModels'>, options: PhotoOptions): Promise<ModelLayer> => {
  const { url: _url, data: _data, lonLat, heading = 0, before, ...shape } = options;

  return map.addModels({
    data: photoModel(await photoBytes(options), shape),
    instances: [{ lonLat, heading }],
    ...(before && { before }),
  });
};
