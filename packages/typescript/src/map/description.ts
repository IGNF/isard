/** A map's description as JSON holds it: the options of `GeoMap.create` that are data (the scene, the camera, the
 * limits), its layers and its controls. Its JSON Schema is made from this type (`scripts/docs/schema.ts`). */

import type { GeoMapOptions } from '../types.ts';

/** A map described in JSON: its scene, its camera, its layers (`map.load`'s descriptions), its controls; `$schema`,
 * the schema an editor checks it with (`https://unpkg.com/isard/dist/map.schema.json`), unread by the map */
export type MapDescription = { $schema?: string } & Pick<
  GeoMapOptions,
  | 'preset'
  | 'body'
  | 'center'
  | 'zoom'
  | 'pitch'
  | 'bearing'
  | 'projection'
  | 'basemap'
  | 'hillshade'
  | 'terrain'
  | 'atmosphere'
  | 'sky'
  | 'background'
  | 'sun'
  | 'quality'
  | 'loading'
  | 'targetFrameRate'
  | 'minZoom'
  | 'maxZoom'
  | 'maxPitch'
  | 'collisions'
  | 'orthographic'
  | 'layers'
  | 'controls'
>;
