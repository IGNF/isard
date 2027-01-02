/**
 * The map's relief, from `setTerrain`'s value (or the map's option `terrain`) to the engine, in the order it is read:
 * the value as the map keeps it, each of its files read in its own grid (`reliefOf`); then the engine call, made with
 * that value and again with the one kept on each new engine, which answers the credits (`sendTerrain`). The engine reads
 * the rest: the models, the sources, their tiles (`isard_layers::relief`).
 */

import { cogGrid } from '../cartography/cog-grid.ts';
import { geoPackageGrid } from '../cartography/geopackage.ts';
import { isCog, isGeoPackage } from '../generated/map/module.ts';
import type { TerrainModel, TerrainOptions, TerrainSource } from '../generated/types.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { absoluteUrl } from '../util/absolute-url.ts';

/** What reads the grid of a relief's file with its first tile */
type FileGrid = ReturnType<typeof cogGrid> | ReturnType<typeof geoPackageGrid>;

/** The relief a map keeps, given again to each new engine */
export interface Relief {
  /** What `setTerrain` took, as the engine reads it (JSON), each file given the index of its grid in `fileGrids` */
  options: string;
  /** What reads the grid of each of its COGs (`cogGrid`) and GeoPackages (`geoPackageGrid`) from its file */
  fileGrids: FileGrid[];
  /** Credits of its models, as the engine gives them */
  attributions: string[];
}

/** The format of a source that is a file read in its own grid, by its `format`, else by its URL's extension;
 * undefined for another source */
const fileFormat = ({ format, url }: TerrainSource): 'cog' | 'geopackage' | undefined => {
  if (format === 'cog' || format === 'geopackage') return format;
  if (format !== undefined || url === undefined) return undefined;
  if (isCog(url)) return 'cog';

  return isGeoPackage(url) ? 'geopackage' : undefined;
};

/**
 * @internal The relief kept from `setTerrain`'s value: undefined when off. The engine reads it (`true`, a model's name, the
 * options with their exaggeration) and its sources itself (`isard_layers::relief::presets`); the grid of each COG and
 * GeoPackage is read from its file with its first tile, which its source names by index
 */
export const reliefOf = (terrain: boolean | TerrainModel | TerrainOptions | undefined): Relief | undefined => {
  if (!terrain) return undefined;
  if (typeof terrain !== 'object') return { options: JSON.stringify(terrain), fileGrids: [], attributions: [] };

  const fileGrids: FileGrid[] = [];
  const read = (source: TerrainSource): TerrainSource & { fileGrid?: number } => {
    const format = fileFormat(source);

    if (!format || source.url === undefined) return source;

    fileGrids.push(format === 'cog' ? cogGrid({ crs: source.crs, ramp: false }) : geoPackageGrid(source.crs));

    // Its file by its absolute URL: the workers read its tiles
    return { ...source, url: absoluteUrl(source.url), format, fileGrid: fileGrids.length - 1 };
  };
  const sources = terrain.sources?.map(read);
  const given = sources && sources.length > 0 ? { ...terrain, sources } : read(terrain);

  return { options: JSON.stringify(given), fileGrids, attributions: [] };
};

/** @internal Gives the engine the relief, none when undefined: the relief to keep, with its credits. One the engine
 * refuses throws */
export const sendTerrain = (engine: Engine, relief: Relief | undefined): Relief | undefined => {
  const attributions = engine.setTerrain(relief?.options, [], relief?.fileGrids ?? []);

  return relief && { ...relief, attributions };
};
