/** The map of the example, described in JSON (map-description.json): the communes around Paris colored by their
 * population, read from the Géoplateforme's WFS by URL; and the other description a button brings it to */
import type { MapDescription } from 'isard';
import description from './map-description.json';

/** The map as map-description.json describes it. TypeScript reads a JSON file's arrays as `number[]`, not as positions:
 * the file is checked against the description's schema instead (scripts/docs/schema.test.ts) */
export const DESCRIPTION = description as unknown as MapDescription;

/** The description with the other basemap: the orthophotos under the communes, their fills lighter; or back */
export const toggled = (spec: MapDescription): MapDescription => {
  const ortho = spec.basemap === 'ign-ortho';
  const layers = spec.layers?.map((layer) =>
    layer.id === 'communes' ? { ...layer, opacity: ortho ? 0.6 : 0.3 } : layer,
  );

  return { ...spec, basemap: ortho ? 'osm-positron' : 'ign-ortho', ...(layers && { layers }) };
};
