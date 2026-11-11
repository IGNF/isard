/** Tiles carried in MBTiles files (TypeScript, React, web component and React Native): Briançon's area, levels 10 to
 * 14, as PLAN IGN's images and as OpenFreeMap's vector tiles */

/** The files: their tiles read in place by range requests, the SQLite pages they need only */
export const FILES = {
  images: 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v9/mbtiles/briancon-plan-ign.mbtiles',
  vector: 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v9/mbtiles/briancon-openfreemap.mbtiles',
};
export type FileKind = keyof typeof FILES;
export const KINDS: FileKind[] = ['images', 'vector'];
export const NAMES: Record<FileKind, string> = { images: 'PLAN IGN images', vector: 'Vector tiles' };

/** Over Briançon and its forts, within the files' area */
export const CAMERA = { center: [6.643, 44.899] as [number, number], zoom: 13.4, pitch: 0, bearing: 0 };
