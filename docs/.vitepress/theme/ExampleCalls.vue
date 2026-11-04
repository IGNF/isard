<script setup lang="ts">
import { withBase } from 'vitepress';
import { computed } from 'vue';
import calls from '../../examples/calls.json';

/** What an example does and where its data comes from, from `docs/examples/calls.json` (`bun run docs:calls`), in
 * words a reader who does not code follows: whether it needs another library than isard, then a small diagram (the
 * architecture's lanes, lighter) from what it adds to the map to the services its data comes from, each function's
 * name under its words */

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
  loadIfc: 'Reads a building model (IFC)',
  readGrids: 'Reads weather data',
  setTerrain: 'Adds the relief',
  vectorTiles: 'Adds a vector map',
  vectors: 'Draws the map as shapes (not images)',
};

/** What the engine and each module do, in plain words */
const MODULES: Record<string, string> = {
  isard_webgpu: 'draws the map on the graphics card (WebGPU)',
  isard_webgl2: 'draws the map on the graphics card (WebGL2)',
  isard_tiles3d: 'reads the 3D tiles and models',
  isard_sog: 'reads the Gaussian splats of a SOG file',
  isard_points: 'reads the point clouds',
  isard_tess: 'turns the map into shapes',
  isard_grid: 'reads the weather files',
};

/** The workers: work done in the background, so that the map stays smooth */
/** What each module is built from, for the developers: its Rust crate (`crates/`), and the file the browser loads */
const CRATES: Record<string, string> = {
  isard_webgpu: 'isard-wgpu + isard-geo · isard_webgpu_bg.wasm',
  isard_webgl2: 'isard-wgpu (webgl) + isard-geo · isard_webgl2_bg.wasm',
  isard_tiles3d: 'isard-tiles3d · isard_tiles3d_bg.wasm',
  isard_sog: 'isard-tiles3d (sog) · isard_sog_bg.wasm',
  isard_points: 'isard-pointcloud · isard_points_bg.wasm',
  isard_tess: 'isard-tess · isard_tess_bg.wasm',
  isard_grid: 'isard-grid · isard_grid_bg.wasm',
};

/** The workers' scripts, for the developers */
const WORKER_FILES: Record<string, string> = {
  basemap: 'basemap.worker.js',
  decoding: 'decoder.worker.js',
};

const WORKERS: Record<string, string> = {
  basemap: 'prepares the map tiles',
  decoding: 'unpacks the 3D data',
};

/** How the other library's code comes: fetched by isard as the example needs it, or built into the example */
const HOW = {
  downloaded: 'loaded only when needed',
  bundled: 'included with the example',
};

const entry = computed(() => (calls as Record<string, Calls>)[props.slug]);
const workers = computed(() => Object.entries(entry.value?.workers ?? {}));
</script>

<template>
  <div v-if="entry" class="calls">
    <div class="deps">
      <span v-if="entry.libraries.length === 0" class="badge alone">✓ isard only: no other library</span>
      <span v-for="lib in entry.libraries" :key="lib.name" class="badge lib">
        Also uses {{ lib.name }} <small>({{ HOW[lib.how] }})</small>
      </span>
    </div>
    <div class="flow">
      <div class="lane">
        <div class="title">What it does</div>
        <div class="cards">
          <div v-for="f in entry.api" :key="f" class="box">
            {{ ACTIONS[f] ?? f }}
            <code>{{ f }}</code>
          </div>
        </div>
      </div>
      <div class="arrow" aria-hidden="true">→</div>
      <div class="lane">
        <div class="title">In your browser</div>
        <div class="cards">
          <div class="box">
            isard
            <code>isard · packages/isard (TypeScript)</code>
            <template v-for="m in entry.page" :key="m">
              <div class="sub">{{ MODULES[m] ?? m }}</div>
              <code v-if="CRATES[m]">{{ CRATES[m] }}</code>
            </template>
          </div>
          <div v-for="lib in entry.libraries" :key="lib.name" class="box lib">
            {{ lib.name }}
            <div class="sub">{{ HOW[lib.how] }}</div>
          </div>
        </div>
      </div>
      <template v-if="workers.length">
        <div class="arrow" aria-hidden="true">→</div>
        <div class="lane">
          <div class="title">In the background</div>
          <div class="cards">
            <div v-for="[worker, modules] in workers" :key="worker" class="box">
              {{ WORKERS[worker] ?? worker }}
              <code v-if="WORKER_FILES[worker]">{{ WORKER_FILES[worker] }}</code>
              <template v-for="m in modules" :key="m">
                <div class="sub">{{ MODULES[m] ?? m }}</div>
                <code v-if="CRATES[m]">{{ CRATES[m] }}</code>
              </template>
            </div>
          </div>
        </div>
      </template>
      <template v-if="entry.services.length">
        <div class="arrow" aria-hidden="true">→</div>
        <div class="lane">
          <div class="title">Its data comes from</div>
          <div class="cards">
            <div v-for="s in entry.services" :key="s" class="box service">{{ s }}</div>
          </div>
        </div>
      </template>
    </div>
    <div class="note">
      Read left to right: what the example asks for, what runs in the page, what runs in the background so that the
      map stays smooth, and the servers it downloads from. How it all fits:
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
.flow {
  display: flex;
  flex-wrap: wrap;
  align-items: stretch;
  gap: 8px;
}
.lane {
  display: flex;
  flex: 1 1 140px;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}
/* The cards in the middle of their lane, the lanes as tall as the longest */
.cards {
  display: flex;
  flex: 1;
  flex-direction: column;
  justify-content: center;
  gap: 6px;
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
.box.lib {
  border-color: var(--vp-c-yellow-1);
}
.box.service {
  color: var(--vp-c-text-2);
}
.sub {
  color: var(--vp-c-text-2);
  font-size: 12px;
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
  .arrow {
    display: none;
  }
}
</style>
