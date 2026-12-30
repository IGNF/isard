/** MapLibre GL JS running the `moves` scenario: the same PLAN IGN grey style */
import { getVersion, Map as MapLibreMap, type MapSourceDataEvent } from 'maplibre-gl';
import { countGpuCalls } from './gpu-calls.ts';
import { countGpuMemory } from './gpu-memory.ts';
import { benchmark, MOVES_START } from './scenario.ts';

const container = document.getElementById('view');
if (!(container instanceof HTMLDivElement)) throw new Error('#view missing');

countGpuCalls();
countGpuMemory();

// The style isard's `ign-plan-grey-vector` draws (packages/typescript/src/cartography/vectortiles/style.ts)
const map = new MapLibreMap({
  container,
  style: 'https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/gris.json',
  ...MOVES_START,
  interactive: false,
  attributionControl: false,
});

// The first image, as the other engines': a frame drawn with one tile there, not MapLibre's `load` event, which waits
// for all of them (https://github.com/maplibre/maplibre-gl-js/blob/v6.23.1/src/ui/events.ts)
let shown = false;
const onTile = (event: MapSourceDataEvent) => {
  if (!event.tile) return;

  map.off('sourcedata', onTile);
  map.once('render', () => {
    shown = true;
  });
};

map.on('sourcedata', onTile);
Object.assign(window, { benchMap: map });
await benchmark({
  name: `MapLibre ${getVersion()}`,
  setPose(): void {},
  setView: (view) => map.jumpTo(view),
  // The style and its tiles loaded, none left to draw again
  idle: () => ({ ground: map.loaded() && map.areTilesLoaded(), mesh: true }),
  shown: () => shown,
  meshTiles: () => 0,
  info: () => '',
});
