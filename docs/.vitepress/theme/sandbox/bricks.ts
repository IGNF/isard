/**
 * The sandbox's bricks: what isard does, each a short piece of code that works on the map of any example (its `map`),
 * dragged into the editor where it is dropped or added at the cursor with a click, the map run again. Each names what
 * it imports from isard (added to the file's imports) and the example it comes from; those that are a layer, a control
 * or a setting of the scene also have their place in a map's description (`spec`), what a click adds to a description
 * shown in JSON. Checked by scripts/sandbox-bricks.test.ts: each compiles against isard's types, each description is
 * valid by the map's schema.
 */

/** What a brick is in a map's description: a layer, a control, or settings of the scene */
export type BrickSpec =
  | { layer: Record<string, unknown> }
  | { control: Record<string, unknown> }
  | { scene: Record<string, unknown> };

export interface Brick {
  /** Its group in the palette */
  group: string;
  title: string;
  /** TypeScript run on the example's `map` (a `GeoMap`), top-level `await` allowed */
  code: string;
  /** What it imports from `isard` (or `isard/<entry>`: `['isard/geoplateforme', 'batiments3d']`) */
  imports?: readonly (string | readonly [entry: string, name: string])[];
  /** The example it comes from */
  example?: string;
  /** Its place in a map's description, when it has one */
  spec?: BrickSpec;
}

/** The communes around Paris from the Géoplateforme's WFS, GeoJSON by URL */
const COMMUNES =
  'https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=ADMINEXPRESS-COG.LATEST:commune' +
  '&OUTPUTFORMAT=application/json&SRSNAME=EPSG:4326&BBOX=48.72,2.15,48.95,2.62,urn:ogc:def:crs:EPSG::4326&COUNT=500';
const POPULATION = [
  'interpolate',
  ['linear'],
  ['get', 'population'],
  0,
  '#f7fbff',
  60000,
  '#3182bd',
  150000,
  '#08306b',
];

export const BRICKS: readonly Brick[] = [
  // ── The scene
  {
    group: 'Basemap and relief',
    title: 'IGN orthophotos',
    code: "map.setBasemap('ign-ortho');",
    example: 'globe',
    spec: { scene: { basemap: 'ign-ortho' } },
  },
  {
    group: 'Basemap and relief',
    title: 'PLAN IGN',
    code: "map.setBasemap('ign-plan');",
    example: 'ign-presets',
    spec: { scene: { basemap: 'ign-plan' } },
  },
  {
    group: 'Basemap and relief',
    title: 'Relief (IGN)',
    code: "map.setTerrain('ign');",
    example: 'relief',
    spec: { scene: { terrain: 'ign' } },
  },
  {
    group: 'Basemap and relief',
    title: 'Sun and shadows, 5 pm',
    code: "map.setSun({ date: new Date('2026-06-21T17:00:00+02:00') });",
    example: 'buildings',
  },
  {
    group: 'Basemap and relief',
    title: 'Globe',
    code: "map.setProjection('globe');",
    example: 'globe',
    spec: { scene: { projection: 'globe' } },
  },
  {
    group: 'Basemap and relief',
    title: 'Lambert-93 view',
    code: "map.setProjection('EPSG:2154');",
    example: 'lambert93',
    spec: { scene: { projection: 'EPSG:2154' } },
  },
  // ── Layers
  {
    group: 'Layers',
    title: 'Communes by population (GeoJSON by URL)',
    code: `await map.load({
  type: 'fills',
  data: '${COMMUNES}',
  color: ${JSON.stringify(POPULATION)},
  opacity: 0.6,
});`,
    example: 'map-description',
    spec: { layer: { type: 'fills', data: COMMUNES, color: POPULATION, opacity: 0.6 } },
  },
  {
    group: 'Layers',
    title: 'PLAN IGN tiles (WMTS)',
    code: "map.addRaster(geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2', { format: 'image/png' }));",
    imports: [['isard/geoplateforme', 'geoplateformeWmts']],
    example: 'ign-presets',
  },
  {
    group: 'Layers',
    title: 'Hillshade (raster tiles)',
    code: `map.addRaster({
  url: 'https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW&STYLE=estompage_grayscale&FORMAT=image/png&TILEMATRIXSET=PM&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}',
  maxZoom: 15,
  opacity: 0.4,
});`,
    example: 'relief',
    spec: {
      layer: {
        type: 'raster',
        url: 'https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW&STYLE=estompage_grayscale&FORMAT=image/png&TILEMATRIXSET=PM&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}',
        maxZoom: 15,
        opacity: 0.4,
      },
    },
  },
  {
    group: 'Layers',
    title: 'Buildings in 3D (BD TOPO)',
    code: 'map.addTiles3d(batiments3d());',
    imports: [['isard/geoplateforme', 'batiments3d']],
    example: 'batiments-3d',
  },
  {
    group: 'Layers',
    title: 'LiDAR HD point cloud',
    code: `map.addPointCloud({
  url: 'https://data.geopf.fr/telechargement/download/LiDARHD-NUALID/NUALHD_1-0__LAZ_LAMB93_KE_2025-06-06/LHD_FXX_0652_6862_PTS_LAMB93_IGN69.copc.laz',
});
map.flyTo({ center: [2.3499, 48.853], zoom: 17, pitch: 55 });`,
    example: 'pointcloud',
  },
  {
    group: 'Layers',
    title: 'A circle where you click',
    code: `map.on('click', ({ lonLat }) => {
  if (lonLat) map.addCircles({ data: [{ type: 'Feature', geometry: { type: 'Point', coordinates: lonLat }, properties: {} }], color: '#e8590c', radius: 8 });
});`,
    example: 'basic',
  },
  // ── Analyses
  {
    group: 'Analyses',
    title: 'Viewshed at the center',
    code: 'map.setViewshed({ position: map.getCamera().center, height: 20, range: 1500 });',
    example: 'viewshed',
  },
  {
    group: 'Analyses',
    title: 'Line of sight across the view',
    code: `const [west, south, east, north] = map.getBounds();

map.addLineOfSight({ from: [west, south, 2], to: [east, north] });`,
    example: 'line-of-sight',
  },
  // ── Controls
  {
    group: 'Controls',
    title: 'Navigation buttons',
    code: "map.addControl(new NavigationControl({ visualizePitch: true }), 'top-right');",
    imports: ['NavigationControl'],
    spec: { control: { type: 'navigation', position: 'top-right', visualizePitch: true } },
  },
  {
    group: 'Controls',
    title: 'Scale bar',
    code: "map.addControl(new ScaleControl(), 'bottom-left');",
    imports: ['ScaleControl'],
    spec: { control: { type: 'scale', position: 'bottom-left' } },
  },
  {
    group: 'Controls',
    title: 'Search a place',
    code: "map.addControl(new SearchControl(), 'top-left');",
    imports: ['SearchControl'],
    example: 'mgrs',
    spec: { control: { type: 'search', position: 'top-left' } },
  },
  {
    group: 'Controls',
    title: 'Coordinates under the pointer',
    code: "map.addControl(new CoordinatesControl(), 'bottom-left');",
    imports: ['CoordinatesControl'],
    example: 'mgrs',
    spec: { control: { type: 'coordinates', position: 'bottom-left' } },
  },
  {
    group: 'Controls',
    title: 'Minimap',
    code: "map.addControl(new MinimapControl(), 'bottom-right');",
    imports: ['MinimapControl'],
    spec: { control: { type: 'minimap', position: 'bottom-right' } },
  },
  // ── Camera
  {
    group: 'Camera',
    title: 'Fly to the Mont Blanc',
    code: 'map.flyTo({ center: [6.8652, 45.8326], zoom: 13, pitch: 60, bearing: -30 }, { duration: 4000 });',
    example: 'relief',
    spec: { scene: { center: [6.8652, 45.8326], zoom: 13, pitch: 60, bearing: -30 } },
  },
  {
    group: 'Camera',
    title: 'Tilt and turn',
    code: 'map.easeTo({ pitch: 60, bearing: 45 }, 1500);',
    spec: { scene: { pitch: 60, bearing: 45 } },
  },
];

/** The palette's groups, in order, with their bricks */
export const GROUPS: readonly { group: string; bricks: readonly Brick[] }[] = [
  ...new Set(BRICKS.map((b) => b.group)),
].map((group) => ({ group, bricks: BRICKS.filter((b) => b.group === group) }));

/** A file's text with the names it imports from isard's entries added, to its existing `import { … } from '…'` or as
 * a new import after its last one */
export const withImports = (text: string, imports: Brick['imports'] = []): string =>
  imports
    .map((i): readonly [string, string] => (typeof i === 'string' ? ['isard', i] : i))
    .reduce((current, [entry, name]) => {
      const named = new RegExp(`import\\s*\\{([^}]*)\\}\\s*from\\s*(['"])${entry.replace('/', '\\/')}\\2;?`);
      const found = named.exec(current);

      if (found) {
        const names = (found[1] ?? '')
          .split(',')
          .map((n) => n.trim())
          .filter(Boolean);

        if (names.some((n) => n.replace(/^type\s+/, '') === name)) return current;

        return current.replace(found[0], `import { ${[...names, name].join(', ')} } from '${entry}';`);
      }

      const lines = current.split('\n');
      const last = lines.reduce((at, line, i) => (/^import\b/.test(line) ? i : at), -1);

      lines.splice(last + 1, 0, `import { ${name} } from '${entry}';`);

      return lines.join('\n');
    }, text);

/** A description shown in JSON with a brick's place added: a layer at the end of its `layers`, a control at the end of
 * its `controls`, settings of the scene over its own; the text unchanged where it is not a description */
export const withSpec = (text: string, spec: BrickSpec): string => {
  let description: unknown;

  try {
    description = JSON.parse(text);
  } catch {
    return text;
  }
  if (typeof description !== 'object' || description === null || Array.isArray(description)) return text;

  const map: Record<string, unknown> = { ...description };
  const list = (key: string): unknown[] => {
    const value = map[key];

    return Array.isArray(value) ? value : [];
  };

  if ('layer' in spec) map.layers = [...list('layers'), spec.layer];
  if ('control' in spec) map.controls = [...list('controls'), spec.control];
  if ('scene' in spec) Object.assign(map, spec.scene);

  return `${JSON.stringify(map, null, 2)}\n`;
};
