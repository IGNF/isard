/** A square of Paris captured as 9.98 million Gaussian splats, cut into 3D Tiles with levels of detail */

/** The capture (CC BY 4.0) converted by `bun run splats:tiles`, served from isard-data by jsDelivr: 770 tiles, the
 * coarse levels' splats merged, compressed in SPZ */
export const TILESET = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v2/splats/martyrs/tileset.json';

export const ATTRIBUTION = 'Splats: © their authors, CC BY 4.0';

/** The square from above, as the drone saw it (the scene is not georeferenced: no basemap under it) */
export const CAMERA = { center: [2.3488, 48.8534] as [number, number], zoom: 17.5, pitch: 35, bearing: 30 };
