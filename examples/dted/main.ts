/**
 * Elevations from DTED (#267): the relief of the Mont Blanc read from a DTED level 1 cell (`.dt1`: 1201 × 1201 posts
 * 3″ apart over its degree, MIL-PRF-89020), composed over the worldwide Terrain Tiles (`terrain.sources`): within the
 * cell's degree its heights, beyond it the tiles'. The cell is read whole on first use, the engine's tiles sampled from
 * it. A file dropped on the page takes `format: 'dted'` with its `blob:` URL.
 */
import { GeoMap } from 'isard';
import { CAMERA, LABEL, SUMMIT, TERRAIN } from '../shared/dted.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  basemap: 'ign-ortho',
  terrain: TERRAIN,
  projection: 'mercator',
});

// The summit named, on the cell's relief
map.addSymbols({ data: SUMMIT, text: (p) => p.name, ...LABEL });
