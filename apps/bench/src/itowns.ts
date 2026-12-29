/** iTowns (the version of junn-apps) running the benchmark's 3D scenes */
import * as itowns from 'itowns';
import { BufferAttribute, type Material, Mesh, type Object3D, PerspectiveCamera } from 'three';
import { MeshoptDecoder } from 'three/examples/jsm/libs/meshopt_decoder.module.js';
import { countGpuMemory } from './gpu-memory.ts';
import { type PointNode, pointsComplete, pointsDrawn } from './point-nodes.ts';
import { benchmark, FOV, LILLE_MESH, ORTHO, type Pose, SSE, START, scenario } from './scenario.ts';
import { BUILDINGS, buildingColor, ELEVATION, LIDAR, POINTS } from './scenes.ts';

const container = document.getElementById('view');
if (!(container instanceof HTMLDivElement)) throw new Error('#view missing');

countGpuMemory();

const name = scenario();
const view = new itowns.GlobeView(container, {
  coord: new itowns.Coordinates('EPSG:4326', START.lon, START.lat, 0),
  range: START.range,
  tilt: 90 - START.tilt,
  heading: START.heading,
});
// Same field of view as the other engines
if (view.camera3D instanceof PerspectiveCamera) {
  view.camera3D.fov = FOV;
  view.camera3D.updateProjectionMatrix();
}

/** A tile of the globe shown with an image of the ortho, not an empty one: the first image (its `initialized` event
 * waits for the whole first level) */
const shown = (): boolean =>
  [...view.tileLayer.info.displayed.tiles].some(
    (tile: { material: { getColorTile(id: string): unknown; colorTileIds: string[] } }) =>
      tile.material.colorTileIds.some((id) => {
        const raster = tile.material.getColorTile(id);

        return (
          typeof raster === 'object' &&
          raster !== null &&
          'level' in raster &&
          typeof raster.level === 'number' &&
          raster.level >= 0
        );
      }),
  );

const ortho = new itowns.WMTSSource({
  url: ORTHO.url,
  crs: 'EPSG:3857',
  name: ORTHO.layer,
  tileMatrixSet: ORTHO.tileMatrixSet,
  format: ORTHO.format,
});
void view.addLayer(new itowns.ColorLayer('ortho', { source: ortho }));

// The IGN's relief, but under the Lille mesh (flat there, as in isard's scene)
if (name !== 'tiles3d') {
  ELEVATION.forEach(({ url, layer, tileMatrixSet, format, zoom }) => {
    const source = new itowns.WMTSSource({ url, crs: 'EPSG:4326', name: layer, tileMatrixSet, format, zoom });
    // The Géoplateforme's no-data; the source in a variable: missing from the constructor's typings
    const config = { noDataValue: -99999, source };

    void view.addLayer(new itowns.ElevationLayer(layer, config));
  });
}

/** A building's color by its `hauteur`, from the tile's structural metadata (iTowns has no style for these tiles):
 * the vertices colored as the tile loads */
const colorBuildings = async (scene: Object3D): Promise<void> => {
  const meshes: Mesh[] = [];

  scene.traverse((object) => {
    if (object instanceof Mesh && object.userData.structuralMetadata && object.userData.meshFeatures) {
      meshes.push(object);
    }
  });
  meshes.forEach((mesh) => {
    const { structuralMetadata, meshFeatures } = mesh.userData;
    const [info] = meshFeatures.getFeatureInfo() as { attribute?: number; propertyTable?: number }[];
    const ids = mesh.geometry.getAttribute(`_feature_id_${info?.attribute ?? 0}`);

    if (!ids || info?.propertyTable === undefined) return;

    const table = info.propertyTable;
    const colors = new Float32Array(ids.count * 3);
    const byId = new Map<number, number[]>();

    /** A feature's color, from its properties' row (once a feature) */
    const color = (id: number): number[] => {
      const known = byId.get(id);

      if (known) return known;

      const data: Record<string, unknown>[] = [];

      structuralMetadata.getPropertyTableData([table], [id], data);

      const hex = buildingColor(data[0]?.hauteur).slice(1);
      const made = [0, 2, 4].map((k) => Number.parseInt(hex.slice(k, k + 2), 16) / 255);

      byId.set(id, made);

      return made;
    };

    for (let i = 0; i < ids.count; i++) {
      colors.set(color(ids.getX(i)), i * 3);
    }
    mesh.geometry.setAttribute('color', new BufferAttribute(colors, 3));
    [mesh.material].flat().forEach((material: Material & { vertexColors?: boolean }) => {
      material.vertexColors = true;
      material.needsUpdate = true;
    });
  });
};

// Bâtiments 3D's meshes are compressed with meshopt
itowns.enableMeshoptDecoder(MeshoptDecoder);

/** The scene's 3D Tiles, at the same screen-space error as isard's */
const tiles =
  name === 'tiles3d' || name === 'buildings'
    ? new itowns.OGC3DTilesLayer(name, {
        source: new itowns.OGC3DTilesSource({ url: name === 'tiles3d' ? LILLE_MESH : BUILDINGS }),
      })
    : undefined;

if (tiles) {
  // The screen-space error target (iTowns' sseThreshold, not in its typings); Bâtiments 3D's own in isard (16)
  tiles.tilesRenderer.errorTarget = name === 'tiles3d' ? SSE : 16;
  itowns.View.prototype.addLayer.call(view, tiles);
  if (name === 'buildings') {
    tiles.tilesRenderer.addEventListener('load-model', ({ scene }: { scene: Object3D }) => {
      void colorBuildings(scene).then(() => view.notifyChange(tiles));
    });
  }
}

// Lambert-93, the LiDAR HD's CRS
itowns.CRS.defs(
  'EPSG:2154',
  '+proj=lcc +lat_0=46.5 +lon_0=3 +lat_1=49 +lat_2=44 +x_0=700000 +y_0=6600000 +ellps=GRS80 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs',
);

/** The scene's point cloud, with the same budget, size and error as isard's */
const points =
  name === 'lidar'
    ? new itowns.CopcLayer('lidar', {
        source: new itowns.CopcSource({ url: LIDAR, crs: 'EPSG:2154' }),
        pointBudget: POINTS.budget,
        pointSize: POINTS.size,
        sseThreshold: POINTS.error,
      })
    : undefined;

if (points) void itowns.View.prototype.addLayer.call(view, points);

/** The point cloud's nodes chosen for the last frame (`_visibleNodes`, not in iTowns' typings) */
const pointNodes = (): Iterable<PointNode> => (points && Reflect.get(points, '_visibleNodes')) ?? [];

/** Nothing of the scene's 3D data left to load: its tiles, or its points once the file's head is read */
const meshComplete = (): boolean => {
  if (tiles) return tiles.tilesRenderer.loadProgress === 1;

  return !points || (points.ready && pointsComplete(pointNodes()));
};

const engine = {
  name: `iTowns ${itowns.REVISION}`,
  setPose(pose: Pose): void {
    void view.controls?.lookAtCoordinate(
      {
        coord: new itowns.Coordinates('EPSG:4326', pose.lon, pose.lat, 0),
        range: pose.range,
        tilt: 90 - pose.tilt,
        heading: pose.heading,
      },
      false,
    );
  },
  idle() {
    const loop = view.mainLoop;

    return {
      // RENDERING_PAUSED (0), not exported by iTowns
      ground: loop.scheduler.commandsWaitingExecutionCount() === 0 && loop.renderingState === 0,
      mesh: meshComplete(),
    };
  },
  shown,
  meshTiles: () => tiles?.tilesRenderer.visibleTiles.size ?? pointsDrawn(pointNodes()),
  info(): string {
    if (points) return `points: ${(pointsDrawn(pointNodes()) / 1e6).toFixed(2)} M drawn`;
    if (!tiles) return '';

    const s = tiles.tilesRenderer.stats;

    return `3D tiles: ${s.visible} visible, ${s.downloading} downloading, ${s.parsing} parsing`;
  },
};

// For inspection from the console
Object.assign(window, { bench: { view, tiles, points } });

// The first phase waits for the view to be loaded: no need to wait for the globe initialization event
void benchmark(engine);
