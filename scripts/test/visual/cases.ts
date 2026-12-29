/**
 * What the visual tests draw: each built example, its other views and its other versions, and how each is opened (its
 * URL, its viewport, its clock). Everything particular to an example lives here, in the tables below; the rest of the
 * tests treat every case alike.
 */
import { existsSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { ALLOWED as CLOSED_NETWORK } from '../../../examples/shared/closed-network.ts';

/** The viewport of every case but those of `VIEWPORTS` */
export const WIDTH = 640;
export const HEIGHT = 400;

/**
 * Examples whose clock is frozen: the globe turns a few degrees a second from performance.now and the rAF timestamps
 * (examples/globe/main.ts), the models' clips on the page's time step by those timestamps (the morphing cube of
 * examples/models). Both are pinned, so nothing moves; they still ask for a frame every frame, so they are done when
 * the network is quiet (no frame check). The engine's own clock (fades, upload budgets) is Date.now, untouched.
 */
const FROZEN = new Set(['globe', 'models']);

/**
 * Examples opened with `?still`: their animation drawn at a fixed time and no frame asked for it (the three.js scene,
 * examples/threejs/main.ts), so they are done once idle like the others, their labels placed
 */
const STILL = new Set(['threejs', 'wind', 'wind-france', 'wind-streets']);

/**
 * Examples whose page asks for a frame every frame whatever it draws (three.js's renderer keeps a loop of its own): done
 * once the network is quiet and their map idle, the page's frames not looked at
 */
const OWN_LOOP = new Set(['threejs']);

/**
 * Views of an example opened at another camera or state (the `#view` of its URL), run with it: the pitched views over
 * the relief of the Moon and Mars, a radar's coverage volume, the vector basemaps' rivers drawn as geometry
 * (`vectors()`), flat and over the relief with no basemap, two small COGs of tests/visual/data (an image draped
 * on a relief, read by the Rust COG reader; made by `uv run scripts/test/visual-cog-data.py`), and the small 3D data
 * of the opt-in 3D examples there (a photomesh's root b3dm, a tile of Bâtiments 3D, SPZ splats, an IFC file; made by
 * `python3 scripts/test/visual-tiles3d-data.py`), so that their decoding tasks are drawn on every run, and a raster
 * layer cut by vector tiles' polygons and by another raster layer's altitudes
 */
const VIEWS: Record<string, [example: string, view: string]> = {
  'moon-tycho': ['moon', 'tycho'],
  'mars-olympus-mons': ['mars', 'olympus-mons'],
  'coverage-volume': ['coverage', 'volume'],
  'mars-valles-marineris': ['mars', 'valles-marineris'],
  'vector-geometry': ['vector', 'geometry'],
  'vector-relief': ['vector', 'relief'],
  'cog-small': ['cog', 'small'],
  'tiles3d-small': ['tiles3d', 'small'],
  'batiments-3d-small': ['batiments-3d', 'small'],
  'splats-small': ['splats', 'small'],
  'ifc-small': ['ifc', 'small'],
  'raster-mask-water': ['raster-mask', 'water'],
  'raster-mask-altitudes': ['raster-mask', 'altitudes'],
};

/**
 * Examples opened with a query: the point cloud with a small point budget (its fixtures, LAZ chunks of the Île de la
 * Cité, stay a few MB)
 */
const QUERIES: Record<string, string> = { pointcloud: '?budget=250000' };

/**
 * Examples on a closed network: the origins their requests may go to besides their page's, any other failing them
 * (refused by isard, a request never reaches the browser's network)
 */
const CLOSED: Record<string, readonly string[]> = { 'closed-network': CLOSED_NETWORK };

/** Smaller viewports where the data is heavy (the fixtures stay small): terrain and hillshade under a pitched camera */
export const VIEWPORTS: Record<string, [number, number]> = {
  relief: [320, 200],
  polar: [320, 200],
  'ogc-grid': [480, 300],
  dted: [320, 200],
  airspace: [480, 300],
  tiles3d: [320, 200],
  'tiles3d-draco': [320, 200],
  models: [480, 300],
  pointcloud: [480, 300],
  'moon-tycho': [240, 150],
  'mars-olympus-mons': [240, 150],
  'mars-valles-marineris': [320, 200],
  'vector-relief': [320, 200],
  'cog-small': [480, 300],
  'tiles3d-small': [320, 200],
  'batiments-3d-small': [320, 200],
  'splats-small': [320, 200],
  'ifc-small': [320, 200],
};

/**
 * Examples run only when named (`bun run test:visual tiles3d`, after `--record tiles3d`): their data is too heavy for
 * the fixtures in the repository, or changes from a run to another, so their fixtures and baselines are not
 * committed.
 *
 * - The Lille photomesh refines down to 5 cm tiles under its pitched camera (~110 b3dm, ~12 MB gzipped); Valles
 *   Marineris (~4 MB more of Mars tiles: the relief of Mars is tested over Olympus Mons).
 * - The prototypes: the viewshed (the relief and the BD TOPO buildings of Montmartre), a radar's coverage over
 *   Grenoble (at an altitude and in space).
 * - External data heavy to record: the panoramas (iTowns' samples; Panoramax's tiles of Paris), web-ifc's 6 MB of
 *   script (the IFC models, the section box), the swipes (two orthophotos, two photomeshes of Strasbourg), the Globe
 *   IGN, Cesium's 3D Tiles samples, the 3D panels, the analyses of the IGN's relief (the profile, the
 *   measure), the orthophotos on Bâtiments 3D's roofs and the building found in it, the private stream,
 *   LiDAR HD (a WMTS over France, the points found by the WFS), the virtual point cloud (64 million points), the COGs
 *   over the Mont Blanc, the relief of several sources, the Gaussian splats, the EPT of Los Angeles, the Potree lion.
 * - Changing from a machine to another or moving: the WFS followed, the performance report, the map in time, the models along paths, the video in the scene, the drone's video.
 */
const OPT_IN = new Set([
  'pointcloud-potree',
  'pointcloud-ept',
  'wfs-tiles',
  'tiles3d',
  'mars-valles-marineris',
  'viewshed',
  'viewshed-mesh',
  'line-of-sight',
  'coverage',
  'coverage-volume',
  'drone-video',
  'diagnostics',
  'swipe-mesh',
  'globe-ign',
  'panoramas',
  'panoramax',
  'panoramax-360',
  'batiments-3d',
  'batiments-3d-theme',
  'ortho-roofs',
  'find-building',
  'ogc-features',
  'private-sources',
  'lidar-hd',
  'vpc',
  'cog',
  'time-series',
  'model-paths',
  'video',
  'projected-image',
  'relief-sources',
  'splats',
  'splats-paris',
  'perf-report',
  'ifc',
  'ifc-scene',
  'section-box',
  'swipe',
  'tiles3d-features',
  'panels',
  'profile',
  'measure',
]);

/**
 * The viewer (apps/viewer/dist), tested as an example: a committed GeoJSON (tests/visual/data) added by its `?data=`
 * query, on no basemap (nothing to record)
 */
const VIEWER = 'viewer';
const VIEWER_PATH = '/viewer/?basemap=none&data=../data/viewer.geojson';

/**
 * An example's other versions, compared with its baseline: `<name>.python` (its script's state replayed by the
 * notebook widget), `<name>.element` (its web component)
 */
export const VARIANTS = ['python', 'element'] as const;
export type Variant = (typeof VARIANTS)[number];

/**
 * Examples whose Python version is not compared: animated, they are drawn at a fixed time only in TypeScript
 * (`?still`), which that version cannot be asked for (the web component's, the same script, can)
 */
const NO_VARIANTS = STILL;

/**
 * Examples whose Python version opens on a Python function given the page's answer (`then=`): the replay has no
 * kernel to run it (examples/python/live/replay.js), so it stays on the map's first view; Panoramax's first photo
 * (`panoramax_picture(..., then=show)`) and the walk's first panorama (`panoramax_sequence(..., then=start)`)
 */
const PYTHON_ANSWERED = new Set(['panoramax', 'panoramax-360']);

/** A picture the tests draw and compare */
export interface Case {
  /** Its name, in the output and the diffs: an example, one of its views, or `<example>.<variant>` */
  name: string;
  /** The example whose baseline it is compared with (`tests/visual/baseline/<base>.png`) */
  base: string;
  /** Another version of the example, never writing its baseline */
  variant?: Variant;
  /** The path opened on the tests' server */
  path: string;
  viewport: [width: number, height: number];
  /** Its clock pinned (`FROZEN`) */
  frozen: boolean;
  /** Its page asks for a frame every frame (`OWN_LOOP`) */
  ownLoop: boolean;
  /** The origins it may reach past its page's, on a closed network; any other fails it */
  allowed?: readonly string[];
}

/** A case's name split into its example and its version */
export const variantOf = (name: string): [example: string, variant: Variant | undefined] => {
  const variant = VARIANTS.find((v) => name.endsWith(`.${v}`));

  return variant ? [name.slice(0, -variant.length - 1), variant] : [name, undefined];
};

/** The query an example is opened with */
const queryOf = (example: string) => (STILL.has(example) ? '?still' : (QUERIES[example] ?? ''));

/** How a case named `name` is opened */
const caseOf = (name: string): Case => {
  const [base, variant] = variantOf(name);
  const [example, view] = VIEWS[name] ?? [name, ''];
  const own = example === VIEWER ? VIEWER_PATH : `/examples/${example}/${queryOf(example)}${view ? `#${view}` : ''}`;
  const paths: Record<Variant, string> = {
    python: `/python-live/${base}/`,
    element: `/examples/element/${base}/${queryOf(base)}`,
  };

  const allowed = CLOSED[base];

  return {
    name,
    base,
    ...(variant ? { variant } : {}),
    path: variant ? paths[variant] : own,
    viewport: VIEWPORTS[base] ?? [WIDTH, HEIGHT],
    frozen: FROZEN.has(base),
    ownLoop: OWN_LOOP.has(base),
    ...(allowed ? { allowed } : {}),
  };
};

/**
 * The cases to run: the built examples (not the local scratch pages, `zz-*`), their views and versions; those named
 * in `only` (an example brings its views and versions, an opt-in one only when named), else all but the opt-in ones,
 * sorted by name (Playwright splits them into shards)
 */
export const casesToRun = (root: string, only: string[]): Case[] => {
  const built = readdirSync(join(root, 'examples'), { withFileTypes: true })
    .filter((e) => e.isDirectory() && !e.name.startsWith('zz-'))
    .filter((e) => existsSync(join(root, 'examples/dist', e.name, 'main.js')))
    .map((e) => e.name)
    .concat(existsSync(join(root, 'apps/viewer/dist/main.js')) ? [VIEWER] : []);
  const views = Object.entries(VIEWS)
    .filter(([, [example]]) => built.includes(example))
    .map(([name]) => name);
  const variants = built.flatMap((name) => [
    ...(!NO_VARIANTS.has(name) && !PYTHON_ANSWERED.has(name) && existsSync(join(root, 'examples/python', `${name}.py`))
      ? [`${name}.python`]
      : []),
    ...(existsSync(join(root, 'examples/dist/element', name, 'main.js')) ? [`${name}.element`] : []),
  ]);
  const chosen = (name: string) => {
    const [example] = variantOf(name);

    if (only.length === 0) return !OPT_IN.has(example);

    return (
      only.includes(name) || only.includes(example) || (only.includes(VIEWS[name]?.[0] ?? '') && !OPT_IN.has(name))
    );
  };

  return [...built, ...views, ...variants].filter(chosen).sort().map(caseOf);
};
