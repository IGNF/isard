/**
 * What a 3D Tiles tileset covers, read from its `tileset.json`: the ground under its root's children (each a city, a
 * département…) as longitude and latitude boxes, for the vector tiles' buildings it stands in place of.
 */

import { ecefToLonLat } from '../geodesy/geodesy.api.ts';
import { fetchOk } from '../util/fetch.ts';
import { isNumbers, isRecord } from '../util/guards.ts';

/** The longitude and latitude box (west, south, east, north) of a bounding volume: a box's eight corners, a region,
 * a sphere's (its radius as degrees at its latitude); undefined for another */
export const volumeLonLat = (volume: unknown): [number, number, number, number] | undefined => {
  if (!isRecord(volume)) return undefined;
  if (isNumbers(volume.region) && volume.region.length >= 4) {
    const [w = 0, s = 0, e = 0, n = 0] = volume.region.map((r) => (r * 180) / Math.PI);

    return [w, s, e, n];
  }

  const corners = (() => {
    if (isNumbers(volume.box) && volume.box.length === 12) {
      const box = volume.box;
      const at = (n: number) => box[n] ?? 0;
      const signs = [-1, 1];

      // The center plus or minus each of the three half axes
      return signs.flatMap((i) =>
        signs.flatMap((j) =>
          signs.map((k) => [0, 1, 2].map((c) => at(c) + i * at(3 + c) + j * at(6 + c) + k * at(9 + c))),
        ),
      );
    }
    if (isNumbers(volume.sphere) && volume.sphere.length === 4) {
      const [cx = 0, cy = 0, cz = 0, r = 0] = volume.sphere;

      return [-r, r].flatMap((d) => [
        [cx + d, cy, cz],
        [cx, cy + d, cz],
        [cx, cy, cz + d],
      ]);
    }

    return undefined;
  })();

  if (!corners) return undefined;

  const points = corners.map(([x = 0, y = 0, z = 0]) => ecefToLonLat(x, y, z));

  return [
    Math.min(...points.map(([lon]) => lon)),
    Math.min(...points.map(([, lat]) => lat)),
    Math.max(...points.map(([lon]) => lon)),
    Math.max(...points.map(([, lat]) => lat)),
  ];
};

/** A box: west, south, east, north (degrees) */
type Box = [number, number, number, number];

/** Whether two boxes overlap */
const overlap = ([w, s, e, n]: Box, [w2, s2, e2, n2]: Box): boolean => w <= e2 && w2 <= e && s <= n2 && s2 <= n;

/** The boxes of a tileset's root's children (its root's alone without children), and the URLs of the tilesets they
 * hold, resolved against the tileset's */
const childrenOf = async (url: string): Promise<{ box: Box; tileset?: string }[]> => {
  const body: unknown = await (await fetchOk(url)).json();
  const root = isRecord(body) && isRecord(body.root) ? body.root : undefined;
  const children = root && Array.isArray(root.children) && root.children.length > 0 ? root.children : [root];

  return children.flatMap((child) => {
    const box = isRecord(child) ? volumeLonLat(child.boundingVolume) : undefined;
    const uri = isRecord(child) && isRecord(child.content) ? child.content.uri : undefined;

    if (!box) return [];

    return typeof uri === 'string' && /\.json($|\?)/.test(uri) ? [{ box, tileset: new URL(uri, url).href }] : [{ box }];
  });
};

/**
 * Where a tileset has content, finer where asked: the boxes of its root's children, and for a child that is a tileset
 * of its own (a département of the IGN's Bâtiments 3D) the boxes of that one's children, read once when a box asked
 * for meets it. Its first boxes alone would spill over the borders (Brussels in the box of the Nord)
 */
export const tilesetCoverage = (url: string) => {
  const root = childrenOf(url);
  const inner = new Map<string, Promise<Box[]>>();

  return {
    /** The boxes of the tileset meeting `box`, as west, south, east and north (degrees) one after the other */
    async within(box: Box): Promise<number[]> {
      const found = await Promise.all(
        (await root)
          .filter((child) => overlap(child.box, box))
          .map(async ({ box: outer, tileset }) => {
            if (!tileset) return [outer];

            const known =
              inner.get(tileset) ??
              childrenOf(tileset).then(
                (children) => children.map((c) => c.box),
                // Its tileset not read: the box as a whole
                () => [outer],
              );

            inner.set(tileset, known);

            return known;
          }),
      );

      return found
        .flat()
        .filter((b) => overlap(b, box))
        .flat();
    },
  };
};
