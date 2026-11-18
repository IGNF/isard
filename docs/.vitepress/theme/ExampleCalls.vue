<script setup lang="ts">
import { withBase } from 'vitepress';
import { computed } from 'vue';
import calls from '../../examples/calls.json';

/** What an example does and where its data comes from, from `docs/examples/calls.json` (`bun run docs:calls`), in
 * words a reader who does not code follows: whether it needs another library than isard, then each function it
 * calls, step by step (who does what: isard in the page, a worker in the background, the graphics card), each step's
 * code under its words for the developers, then the services its data comes from */

interface Calls {
  api: string[];
  page: string[];
  workers: Record<string, string[]>;
  services: string[];
  libraries: { name: string; how: 'downloaded' | 'bundled' }[];
}

const props = defineProps<{ slug: string }>();

/** What each function does, in plain words */
const ACTIONS: Record<string, string> = {
  'GeoMap.create': 'Opens a map',
  addCircles: 'Draws points as circles',
  addCustomLayer: 'Draws its own 3D scene',
  addExtrusions: 'Raises buildings in 3D',
  addFills: 'Colors areas',
  addFlow: 'Animates a wind or a current',
  addGround: 'Paints the ground with its own shader',
  addLines: 'Draws lines',
  addModels: 'Places 3D models',
  addNetwork: 'Draws a network of roads',
  addPanoramas: 'Shows street-level panoramas',
  addPhoto: 'Lays a photo over the scene',
  addPointCloud: 'Adds a point cloud',
  addRaster: 'Adds an image layer (photos, maps, relief)',
  addSplats: 'Places a file of Gaussian splats',
  addSymbols: 'Writes labels and icons',
  addTiles3d: 'Adds a 3D city or object',
  followWfs: 'Follows a WFS as the map moves',
  loadIfc: 'Reads a building model (IFC)',
  loadShapefile: 'Reads a Shapefile',
  readGrids: 'Reads weather data',
  lidarHdFiles: 'Finds the LiDAR HD files in view',
  play: "Runs the map's clock",
  report: 'Measures where the time goes',
  setTerrain: 'Adds the relief',
  streetWind: 'Computes the wind in the streets',
  vectorTiles: 'Adds a vector map',
  vectors: 'Draws the map as shapes (not images)',
  vpcFiles: 'Reads a virtual point cloud',
};

/** Who does a step: the page's TypeScript, a worker, the engine on the GPU, or another library */
type Who = 'page' | 'engine' | 'basemap' | 'decoding' | 'gpu' | 'web-ifc' | 'three.js';

/** Each function, step by step: who does what, in plain words */
const STEPS: Record<string, [Who, string, string?][]> = {
  'GeoMap.create': [
    ['page', 'sets up the map, its camera and the mouse and touch gestures'],
    ['gpu', 'draws the sky, the globe and the ground at each frame'],
  ],
  addRaster: [
    ['page', 'asks the server for the image tiles in view, finer as you zoom in'],
    ['gpu', 'drapes them over the ground, the relief included'],
  ],
  setTerrain: [
    [
      'basemap',
      'downloads the relief tiles and turns their pixels into heights',
      'basemap.worker.js · basemap/terrain.ts',
    ],
    ['gpu', 'raises the ground to them, the images draped over'],
  ],
  vectorTiles: [
    [
      'basemap',
      'downloads the vector tiles and paints them with the style, as images',
      'basemap.worker.js · basemap/raster.ts',
    ],
    ['gpu', 'drapes the images over the ground'],
  ],
  vectors: [
    [
      'basemap',
      'cuts the vector tiles into shapes: areas, lines, buildings, labels',
      'basemap.worker.js · isard-core · isard_tess_bg.wasm',
    ],
    ['gpu', 'draws the shapes in 3D, sharp at any zoom'],
  ],
  addLines: [
    ['engine', 'turns the lines into strips of triangles'],
    ['gpu', 'draws them with their width and color'],
  ],
  addCircles: [
    ['engine', 'places one circle at each point'],
    ['gpu', 'draws them all in one go'],
  ],
  addFills: [
    ['engine', 'cuts the areas into triangles'],
    ['gpu', 'colors them over the ground'],
  ],
  addExtrusions: [
    ['engine', 'raises each footprint into walls and a roof'],
    ['gpu', 'draws the buildings with light and shadows'],
  ],
  addSymbols: [
    ['engine', 'places the labels and icons so they do not overlap'],
    ['gpu', 'draws their text and images'],
  ],
  addTiles3d: [
    [
      'engine',
      'reads the tileset and picks the tiles the view needs, coarser far away',
      'isard-tiles3d in isard_webgpu_bg.wasm',
    ],
    [
      'decoding',
      'downloads each tile and unpacks it: meshes, compressed geometry and textures',
      'decoder.worker.js · isard-tiles3d · isard_tiles3d_bg.wasm',
    ],
    ['gpu', 'draws the tiles, the finer ones replacing the coarser'],
  ],
  addSplats: [
    [
      'decoding',
      'downloads the SOG file and decodes its images into millions of splats',
      'decoder.worker.js · isard-tiles3d (sog) · isard_sog_bg.wasm',
    ],
    ['gpu', 'sorts the splats back to front and blends them'],
  ],
  addPointCloud: [
    [
      'engine',
      'reads the index of the file and picks the parts the view needs',
      'isard-pointcloud in isard_webgpu_bg.wasm',
    ],
    [
      'decoding',
      'downloads each part and decompresses its points (LAZ)',
      'decoder.worker.js · isard-pointcloud · isard_points_bg.wasm',
    ],
    ['gpu', 'draws the points with their colors'],
  ],
  addModels: [
    [
      'decoding',
      'downloads the 3D models and unpacks them',
      'decoder.worker.js · isard-tiles3d · isard_tiles3d_bg.wasm',
    ],
    ['gpu', 'draws each copy where it is placed'],
  ],
  loadIfc: [
    ['web-ifc', 'reads the building file (IFC) into walls, slabs and windows'],
    ['gpu', 'draws them as 3D models'],
  ],
  readGrids: [
    [
      'basemap',
      'reads the weather files (GRIB2, NetCDF) into grids of values',
      'basemap.worker.js · isard-grid · isard_grid_bg.wasm',
    ],
    ['gpu', 'colors the map from them'],
  ],
  addFlow: [['gpu', 'moves thousands of particles along the wind, on the graphics card']],
  addGround: [['gpu', "paints the ground with the example's own shader"]],
  addNetwork: [
    ['engine', 'cuts the network into pieces it can show or hide quickly'],
    ['gpu', 'draws the roads with their widths'],
  ],
  addPanoramas: [
    ['page', 'downloads the photos around the camera'],
    ['gpu', 'draws them as a sphere you look out from'],
  ],
  addPhoto: [
    ['page', 'downloads the photo and the camera it was taken from'],
    ['gpu', 'projects it onto the scene'],
  ],
  addCustomLayer: [['three.js', "draws its own scene with the map's graphics card and camera"]],
  streetWind: [
    [
      'basemap',
      'lays the streets and buildings on a grid and works out the wind between them',
      'basemap.worker.js · street-wind.ts',
    ],
    ['gpu', 'animates it along the streets'],
  ],
  lidarHdFiles: [['page', "asks the IGN's catalogue which LiDAR HD files cover the view", 'geoplateforme.ts']],
  vpcFiles: [['page', 'reads the virtual point cloud (VPC) and lists the files it gathers', 'layers/pointclouds.ts']],
  play: [
    ['page', 'moves the time on each frame, and tells the layers that follow it', 'map/clock.ts'],
    [
      'engine',
      "shows what follows the time: another time's tiles over the old ones, models along their paths",
      'isard-wgpu · render/layers/raster.rs · render/layers/models.rs',
    ],
  ],
  report: [
    ['page', 'records the frames, the downloads and the stalls for a few seconds', 'map/report.ts'],
    ['gpu', 'times each layer on the graphics card', 'isard-wgpu · engine/timing.rs'],
    ['page', 'names what holds the map back, and what to do', 'map/report.ts'],
  ],
};

/** The vector tiles of a map drawn as shapes (`vectors`): read only, the shapes cut and drawn by `vectors`' steps */
const AS_SHAPES: [Who, string, string?][] = [
  ['basemap', 'downloads the vector tiles and reads their style', 'basemap.worker.js · basemap/vectorstyle.ts'],
];

/** Who, for the developers: the code that does it (its crate, its file) */
const WHO: Record<Who, { name: string; code: string }> = {
  page: { name: 'isard', code: 'packages/typescript (TypeScript)' },
  engine: { name: 'isard engine', code: 'isard-wgpu + isard-core · isard_webgpu_bg.wasm' },
  gpu: { name: 'graphics card', code: 'isard-wgpu · WebGPU' },
  basemap: { name: 'in the background', code: 'basemap.worker.js' },
  decoding: { name: 'in the background', code: 'decoder.worker.js' },
  'web-ifc': { name: 'web-ifc', code: 'web-ifc (loaded only when needed)' },
  'three.js': { name: 'three.js', code: 'three (included with the example)' },
};

/** How the other library's code comes: fetched by isard as the example needs it, or built into the example */
const HOW = {
  downloaded: 'loaded only when needed',
  bundled: 'included with the example',
};

const entry = computed(() => (calls as Record<string, Calls>)[props.slug]);
// The report last: it measures what the others do
const steps = computed(() =>
  [...(entry.value?.api ?? [])]
    .sort((a, b) => Number(a === 'report') - Number(b === 'report'))
    .map((f) => ({
      f,
      steps: (f === 'vectorTiles' && entry.value?.api.includes('vectors') ? AS_SHAPES : STEPS[f]) ?? [],
    })),
);
</script>

<template>
  <div v-if="entry" class="calls">
    <div class="deps">
      <span v-if="entry.libraries.length === 0" class="badge alone">✓ isard only: no other library</span>
      <span v-for="lib in entry.libraries" :key="lib.name" class="badge lib">
        Also uses {{ lib.name }} <small>({{ HOW[lib.how] }})</small>
      </span>
    </div>
    <div class="rows">
      <div v-for="{ f, steps: row } in steps" :key="f" class="row">
        <div class="box call">
          {{ ACTIONS[f] ?? f }}
          <code>{{ f }}</code>
        </div>
        <template v-for="([who, does, code], i) in row" :key="i">
          <div class="arrow" aria-hidden="true">→</div>
          <div class="box step" :class="who">
            <div class="who">{{ WHO[who].name }}</div>
            {{ does }}
            <code>{{ code ?? WHO[who].code }}</code>
          </div>
        </template>
      </div>
    </div>
    <div v-if="entry.services.length" class="services">
      <span class="title">Its data comes from</span>
      <span v-for="s in entry.services" :key="s" class="box service">{{ s }}</span>
    </div>
    <div class="note">
      Each line: what the example asks for, then who does it, step by step: isard in the page, its workers in the
      background (so that the map stays smooth), the graphics card. How it all fits:
      <a :href="withBase('/architecture')">architecture</a>.
    </div>
  </div>
</template>

<style scoped>
.calls {
  margin: 16px 0;
  padding: 14px 16px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg-soft);
  font-size: 13px;
}
.deps {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 12px;
}
.badge {
  padding: 2px 10px;
  border-radius: 999px;
  font-weight: 600;
}
.badge.alone {
  color: var(--vp-c-green-1);
  background: var(--vp-c-green-soft);
}
.badge.lib {
  color: var(--vp-c-yellow-1);
  background: var(--vp-c-yellow-soft);
}
.badge small {
  font-weight: 400;
}
.rows {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
/* A call, then its steps: as wide as they need, wrapped on a narrow page */
.row {
  display: grid;
  grid-template-columns: minmax(130px, 1fr) auto repeat(3, minmax(0, 1.6fr) auto);
  align-items: stretch;
  gap: 6px;
}
.row > .arrow:last-child {
  display: none;
}
.services {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-top: 10px;
}
.who {
  color: var(--vp-c-text-2);
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
}
.box.call {
  font-weight: 600;
}
.box.step.gpu {
  border-color: var(--vp-c-brand-soft);
}
.box.step.basemap,
.box.step.decoding {
  border-style: dashed;
}
.box.step.web-ifc,
.box.step.three\.js {
  border-color: var(--vp-c-yellow-1);
}
.title {
  color: var(--vp-c-text-2);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
}
.box code {
  display: block;
  width: fit-content;
  margin-top: 2px;
  font-size: 11px;
  overflow-wrap: anywhere;
}
.box {
  padding: 4px 8px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 8px;
  background: var(--vp-c-bg);
}
.box.service {
  color: var(--vp-c-text-2);
}
.arrow {
  align-self: center;
  color: var(--vp-c-text-3);
  font-size: 18px;
}
.note {
  margin-top: 10px;
  color: var(--vp-c-text-3);
  font-size: 12px;
}
@media (max-width: 640px) {
  .row {
    grid-template-columns: 1fr;
  }
  .arrow {
    display: none;
  }
}
</style>
