/** isard running the benchmark scenarios */
import { batiments3d, GeoMap, type GeoMapOptions, type Tiles3dLayer } from 'isard';
import { countGpuCalls } from './gpu-calls.ts';
import { countGpuMemory } from './gpu-memory.ts';
import { benchmark, FOV, LILLE_MESH, MOVES_START, type Pose, SSE, START, scenario } from './scenario.ts';
import { BUILDINGS, buildingColor, LIDAR, POINTS } from './scenes.ts';

const found = document.getElementById('view');
if (!(found instanceof HTMLDivElement)) throw new Error('#view missing');
const container: HTMLDivElement = found;

countGpuMemory();

/** Zoom whose camera distance is `range` metres at latitude `lat` (`MapLibre` conventions, same field of view) */
const zoom = (range: number, lat: number): number => {
  const centerDistance = (0.5 * container.clientHeight) / Math.tan(((FOV / 2) * Math.PI) / 180);
  const metresAround = 2 * Math.PI * 6_378_137 * Math.cos((lat * Math.PI) / 180);

  return Math.log2(((centerDistance / range) * metresAround) / 512);
};

const name = scenario();

/** A tile of its own drawn by a raster layer of `map`, not only stand-ins for tiles to come: the first image */
const shown = (map: GeoMap) => (): boolean => map.stats().some((l) => l.loaded > 0 && l.drawn > l.standIns);

if (name === 'moves') {
  countGpuCalls();

  // geo-reach's basemap (issue #138): PLAN IGN grey drawn from its vector tiles, flat, no hillshade nor sky
  const map = await GeoMap.create(container, {
    basemap: 'ign-plan-grey-vector',
    projection: 'mercator',
    hillshade: 0,
    sky: false,
    ...MOVES_START,
    interactive: false,
  });

  Object.assign(window, { benchMap: map });
  await benchmark({
    name: 'isard',
    setPose(): void {},
    setView: (view) => map.setCamera(view),
    // Nothing loading or waiting in the raster layers (the basemap's tiles drawn by its worker among them)
    idle: () => ({ ground: map.stats().every((l) => l.inFlight === 0 && l.queued === 0), mesh: true }),
    shown: shown(map),
    meshTiles: () => 0,
    info: () => '',
  });
} else {
  // The IGN's ortho on the globe; its relief under the buildings (their heights are altitudes), the points and the
  // mountains
  const options: GeoMapOptions = {
    basemap: 'ign-ortho',
    center: [START.lon, START.lat],
    zoom: zoom(START.range, START.lat),
    interactive: false,
    ...(name !== 'tiles3d' && { terrain: { model: 'ign' } }),
  };
  const map = await GeoMap.create(container, options);
  // The 3D data of the scene: a 3D Tiles layer, or a point cloud
  const tilesets: Partial<Record<typeof name, () => Tiles3dLayer>> = {
    tiles3d: () => map.addTiles3d({ url: LILLE_MESH, maxScreenSpaceError: SSE }),
    buildings: () =>
      map.addTiles3d(batiments3d({ url: BUILDINGS, featureColor: (properties) => buildingColor(properties.hauteur) })),
  };
  const mesh = tilesets[name]?.();
  const points =
    name === 'lidar'
      ? map.addPointCloud({
          url: LIDAR,
          pointBudget: POINTS.budget,
          pointSize: POINTS.size,
          sizeMode: 'fixed',
          maxScreenSpaceError: POINTS.error,
          edl: false,
        })
      : undefined;

  /** The point cloud's counters (a COPC file's: nodes and points) */
  const cloud = () => {
    const stats = points?.stats();

    return stats && 'nodes' in stats ? stats : undefined;
  };

  // For inspection from the console
  Object.assign(window, { benchMap: map, benchMesh: mesh, benchPoints: points });

  await benchmark({
    name: 'isard',
    setPose(pose: Pose): void {
      map.setCamera({
        center: [pose.lon, pose.lat],
        zoom: zoom(pose.range, pose.lat),
        pitch: pose.tilt,
        bearing: pose.heading,
      });
    },
    idle() {
      return {
        // Same criterion as the others: nothing loading or waiting (a tile missing on the server keeps its ancestor as
        // a stand-in for good)
        ground: map.stats().every((l) => l.inFlight === 0 && l.queued === 0),
        mesh: (mesh?.stats()?.inFlight ?? 0) === 0 && (cloud()?.inFlight ?? 0) === 0,
      };
    },
    shown: shown(map),
    meshTiles: () => mesh?.stats()?.drawn ?? cloud()?.points ?? 0,
    info(): string {
      const s = mesh?.stats();
      const p = cloud();

      if (s) return `3D tiles: ${s.drawn} drawn, ${s.loaded} kept (${s.gpuMb.toFixed(0)} MB)`;
      if (p) return `points: ${(p.points / 1e6).toFixed(2)} M drawn in ${p.nodes} nodes (${p.gpuMb.toFixed(0)} MB)`;

      return '';
    },
  });
}
