/** A Shapefile on the map: the communes around Lyon (the IGN's ADMIN EXPRESS, in Lambert-93), and the Shapefiles a
 * user drops (zipped, or a `.shp` with its parts) */
import type { Feature, FeatureFile } from 'isard';

/** A commune's attributes as the Shapefile's columns name them (cut to ten characters) */
export type Commune = { nom_offici: string; population: number; code_insee: string };

/** Lyon and its communes, seen from above, north up */
export const CAMERA = { center: [4.87, 45.79] as [number, number], zoom: 10.4, pitch: 0, bearing: 0 };

/** Colors of the population (inhabitants) */
export const RAMP: [number, string][] = [
  [0, '#fff5eb'],
  [5_000, '#fdbe85'],
  [20_000, '#fd8d3c'],
  [100_000, '#d94701'],
  [500_000, '#7f2704'],
];

/** The Shapefiles among dropped files: each zip, and each `.shp` with the parts beside it (`.dbf`, `.prj`, `.cpg`) */
export const shapefilesOf = (files: Iterable<File>): Promise<FeatureFile>[] => {
  const all = Array.from(files);
  const beside = (shp: File, extension: string) =>
    all.find((f) => f.name.toLowerCase() === shp.name.toLowerCase().replace(/\.shp$/, `.${extension}`));

  return all.flatMap((file) => {
    if (/\.zip$/i.test(file.name)) {
      return [file.arrayBuffer().then((bytes): FeatureFile => ({ bytes: new Uint8Array(bytes), format: 'shapefile' }))];
    }
    if (!/\.shp$/i.test(file.name)) return [];

    const [dbf, prj, cpg] = ['dbf', 'prj', 'cpg'].map((extension) => beside(file, extension));

    return [
      (async () =>
        ({
          parts: {
            shp: new Uint8Array(await file.arrayBuffer()),
            ...(dbf ? { dbf: new Uint8Array(await dbf.arrayBuffer()) } : {}),
            ...(prj ? { prj: await prj.text() } : {}),
            ...(cpg ? { cpg: await cpg.text() } : {}),
          },
          format: 'shapefile',
        }) satisfies FeatureFile)(),
    ];
  });
};

/** The box of features' positions: west, south, east, north; undefined without any */
export const boundsOf = (features: readonly Feature[]): [number, number, number, number] | undefined => {
  const box = [Infinity, Infinity, -Infinity, -Infinity];
  const visit = (value: unknown): void => {
    if (!Array.isArray(value)) return;
    if (typeof value[0] === 'number' && typeof value[1] === 'number') {
      const [x, y] = value as [number, number];

      box[0] = Math.min(box[0] as number, x);
      box[1] = Math.min(box[1] as number, y);
      box[2] = Math.max(box[2] as number, x);
      box[3] = Math.max(box[3] as number, y);
      return;
    }
    value.forEach(visit);
  };

  features.forEach((f) => {
    if (f.geometry && 'coordinates' in f.geometry) visit(f.geometry.coordinates);
  });

  return Number.isFinite(box[0]) ? (box as [number, number, number, number]) : undefined;
};
