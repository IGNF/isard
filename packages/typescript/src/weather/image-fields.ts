/** The fields of a flow layer read from an image (`GeoMap.flowFieldsFromImage`): decoded here, read by the engine */

import type { FlowField, ImageFields } from '../generated/types.ts';
import type { GeoMap } from '../map.ts';
import { imagePixels } from '../util/image-pixels.ts';

export const flowFieldsFromImage = async (
  map: Pick<GeoMap, 'engine'>,
  url: string | URL,
  fields: ImageFields,
  init?: RequestInit,
): Promise<FlowField[]> => {
  const { data, width } = await imagePixels(url, init);

  return map.engine.flowFieldsFromPixels(new Uint8Array(data.buffer), width, fields);
};
