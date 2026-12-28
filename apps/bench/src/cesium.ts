/**
 * CesiumJS running the benchmark's 3D Tiles scenes, without Cesium ion: the ortho of the Géoplateforme on the
 * ellipsoid, the RGE ALTI under the buildings as iTowns reads it (`relief`). It reads no COPC: no `lidar` scene. Cesium is the
 * build's global (`cesium.html` loads `Cesium.js` and its workers from `dist/cesium/`).
 */
import type * as CesiumModule from 'cesium';
import { countGpuMemory } from './gpu-memory.ts';
import { benchmark, FOV, LILLE_MESH, ORTHO, type Pose, SSE, START, scenario } from './scenario.ts';
import { BUILDINGS, buildingColor, ELEVATION } from './scenes.ts';

/** Its types leave its version out */
declare const Cesium: typeof CesiumModule & { VERSION: string };

const container = document.getElementById('view');
if (!(container instanceof HTMLDivElement)) throw new Error('#view missing');

countGpuMemory();

const name = scenario();
if (name === 'lidar') throw new Error('CesiumJS: no lidar scene');

const ortho = new Cesium.WebMapTileServiceImageryProvider({
  url: ORTHO.url,
  layer: ORTHO.layer,
  style: 'normal',
  format: ORTHO.format,
  tileMatrixSetID: ORTHO.tileMatrixSet,
  maximumLevel: 19,
});
/** A tile of the ortho received: the first image */
let orthoShown = false;
const requestImage = ortho.requestImage.bind(ortho);

ortho.requestImage = (x, y, level, request) => {
  const image = requestImage(x, y, level, request);

  void image?.then(() => {
    orthoShown = true;
  });

  return image;
};

/** Samples of a relief tile, a side */
const SIZE = 256;
/** The finest level of the RGE ALTI's grids; finer tiles are cut out of it */
const FINEST = Math.max(...ELEVATION.map((grid) => grid.zoom.max));
/** Its tiles, by their key, while the finer ones are cut out of them */
const finest = new Map<string, Promise<Float32Array>>();

/** A tile of the IGN's relief, 32-bit floats of the WMTS, as iTowns reads it: the SRTM3 far away, the RGE ALTI
 * close; its tiles match Cesium's geographic tiling (2 × 1 at level 0) */
const reliefTile = async (x: number, y: number, level: number): Promise<Float32Array> => {
  const grid = ELEVATION.find((g) => level >= g.zoom.min && level <= g.zoom.max);

  if (!grid) return new Float32Array(SIZE * SIZE);

  const url =
    `${grid.url}?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=${grid.layer}&STYLE=normal` +
    `&TILEMATRIXSET=${grid.tileMatrixSet}&TILEMATRIX=${level}&TILEROW=${y}&TILECOL=${x}` +
    `&FORMAT=${encodeURIComponent(grid.format)}`;
  const response = await fetch(url);
  const heights = response.ok ? new Float32Array(await response.arrayBuffer()) : new Float32Array(SIZE * SIZE);

  // The Géoplateforme's no-data at sea level
  return heights.map((h) => (h < -9999 ? 0 : h));
};

/** A tile finer than the grids, cut out of its ancestor at the finest level (bilinear) */
const finerTile = async (x: number, y: number, level: number): Promise<Float32Array> => {
  const scale = 2 ** (level - FINEST);
  const [ax, ay] = [Math.floor(x / scale), Math.floor(y / scale)];
  const key = `${ax}/${ay}`;
  const known = finest.get(key) ?? reliefTile(ax, ay, FINEST);

  finest.set(key, known);
  if (finest.size > 64) finest.delete(finest.keys().next().value ?? key);

  const ancestor = await known;
  const [ox, oy] = [((x % scale) * SIZE) / scale, ((y % scale) * SIZE) / scale];

  const at = (col: number, row: number): number =>
    ancestor[Math.min(SIZE - 1, row) * SIZE + Math.min(SIZE - 1, col)] ?? 0;

  return Float32Array.from({ length: SIZE * SIZE }, (_, i) => {
    // The sample's place in the ancestor, the tile's edges on its own
    const x = ox + ((i % SIZE) / (SIZE - 1)) * (SIZE / scale);
    const y = oy + (Math.floor(i / SIZE) / (SIZE - 1)) * (SIZE / scale);
    const [col, row] = [Math.floor(x), Math.floor(y)];
    const [fx, fy] = [x - col, y - row];
    const top = at(col, row) * (1 - fx) + at(col + 1, row) * fx;
    const bottom = at(col, row + 1) * (1 - fx) + at(col + 1, row + 1) * fx;

    return top * (1 - fy) + bottom * fy;
  });
};

const relief = new Cesium.CustomHeightmapTerrainProvider({
  width: SIZE,
  height: SIZE,
  callback: (x, y, level) => (level > FINEST ? finerTile(x, y, level) : reliefTile(x, y, level)),
});

const widget = new Cesium.CesiumWidget(container, {
  baseLayer: new Cesium.ImageryLayer(ortho),
  // The relief under the buildings, as in the other engines (flat under the Lille mesh)
  terrainProvider: name === 'tiles3d' ? new Cesium.EllipsoidTerrainProvider() : relief,
  // Continuous rendering, as the other engines
  requestRenderMode: false,
});
const { scene, camera } = widget;

/** The vertical field of view shared by the engines: Cesium's `fov` is the horizontal one on a wide canvas */
const setFov = (): void => {
  const aspect = container.clientWidth / container.clientHeight;
  const vertical = Cesium.Math.toRadians(FOV);

  if (camera.frustum instanceof Cesium.PerspectiveFrustum) {
    camera.frustum.fov = aspect > 1 ? 2 * Math.atan(Math.tan(vertical / 2) * aspect) : vertical;
  }
};

setFov();

/** The scene's 3D Tiles, at the same screen-space error as the other engines (Bâtiments 3D's own in isard: 16) */
const tiles =
  name === 'relief'
    ? undefined
    : await Cesium.Cesium3DTileset.fromUrl(name === 'tiles3d' ? LILLE_MESH : BUILDINGS, {
        maximumScreenSpaceError: name === 'tiles3d' ? SSE : 16,
      });

if (tiles && name === 'tiles3d') {
  // The photomesh shown unlit, as in the other engines
  tiles.customShader = new Cesium.CustomShader({ lightingModel: Cesium.LightingModel.UNLIT });
} else if (tiles) {
  // Colored by their height to the eaves, the same ramp as the other engines
  const steps = [6, 12, 20, 30];
  // A 3D Tiles style's variable, in its own expression language (not a template literal's)
  const height = '$' + '{hauteur}';

  tiles.style = new Cesium.Cesium3DTileStyle({
    color: {
      conditions: [
        [`${height} === undefined`, `color('${buildingColor(0)}')`],
        ...steps.map((h) => [`Number(${height}) < ${h}`, `color('${buildingColor(h - 0.5)}')`]),
        ['true', `color('${buildingColor(Infinity)}')`],
      ],
    },
  });
}
if (tiles) scene.primitives.add(tiles);

/** The pose asked last, placed again at each frame: its target follows the relief as it loads */
let asked: Pose = START;

const place = (pose: Pose): void => {
  // The target on the ground, as the other engines put it (its height in the relief tiles loaded)
  const ground = scene.globe.getHeight(Cesium.Cartographic.fromDegrees(pose.lon, pose.lat)) ?? 0;

  camera.lookAt(
    Cesium.Cartesian3.fromDegrees(pose.lon, pose.lat, ground),
    new Cesium.HeadingPitchRange(
      Cesium.Math.toRadians(pose.heading),
      Cesium.Math.toRadians(pose.tilt - 90),
      pose.range,
    ),
  );
  // Free again, the transform of lookAt left
  camera.lookAtTransform(Cesium.Matrix4.IDENTITY);
};

const setPose = (pose: Pose): void => {
  asked = pose;
  place(pose);
};

scene.preRender.addEventListener(() => place(asked));

/** Tiles of the tileset drawn in the last frame (its statistics, not in its typings) */
const selected = (): number => {
  if (!tiles) return 0;

  const statistics: unknown = Reflect.get(tiles, '_statistics');
  const count = typeof statistics === 'object' && statistics !== null ? Reflect.get(statistics, 'selected') : 0;

  return typeof count === 'number' ? count : 0;
};

// For inspection from the console
Object.assign(window, { bench: { widget, tiles } });

await benchmark({
  name: `CesiumJS ${Cesium.VERSION}`,
  setPose,
  idle: () => ({ ground: scene.globe.tilesLoaded, mesh: tiles?.tilesLoaded ?? true }),
  shown: () => orthoShown,
  meshTiles: selected,
  info: () => (tiles ? `3D tiles: ${selected()} drawn, ${tiles.tilesLoaded ? 'loaded' : 'loading'}` : ''),
});
