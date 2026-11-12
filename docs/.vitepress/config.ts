import { existsSync, readFileSync } from 'node:fs';
import { defineConfigWithTheme } from 'vitepress';
import type { ThemeConfig } from './theme/theme-config.ts';

/** The API reference, generated from the package's declarations by TypeDoc (`typedoc`, before `vitepress`) */
const referenceSidebar = new URL('../reference/typedoc-sidebar.json', import.meta.url);
const reference = existsSync(referenceSidebar) ? JSON.parse(readFileSync(referenceSidebar, 'utf8')) : [];

/** The version of the package, shown at the right of the navigation */
/** Where the site is served: `/isard/` on GitHub Pages under the repository's name, `DOCS_BASE` elsewhere (`/` for a
 * private site, served at the root of its own domain) */
const base = process.env.DOCS_BASE || '/isard/';

/** The repository the site links to (its sources, its release notes): `DOCS_REPO` where it is built from another */
const repo = process.env.DOCS_REPO || 'https://github.com/IGNF/isard';

const { version } = JSON.parse(readFileSync(new URL('../../packages/isard/package.json', import.meta.url), 'utf8')) as {
  version: string;
};

/** The guide's sidebar, by theme: also beside the architecture page */
const guide = [
  {
    text: 'Start',
    items: [
      { text: 'Getting started', link: '/guide/getting-started' },
      { text: 'Concepts', link: '/guide/concepts' },
      { text: 'A web component', link: '/guide/web-component' },
      { text: 'Immersive views', link: '/guide/xr' },
      { text: 'Coming from iTowns', link: '/guide/from-itowns' },
    ],
  },
  {
    text: 'Maps and data',
    items: [
      { text: 'Basemaps and relief', link: '/guide/basemaps' },
      { text: 'Géoplateforme (IGN) data', link: '/guide/geoplateforme' },
      { text: 'OGC APIs', link: '/guide/ogcapi' },
      { text: 'Projections', link: '/guide/projections' },
      { text: 'Working in Lambert-93', link: '/guide/lambert93' },
      { text: 'MGRS and UTM', link: '/guide/mgrs' },
      { text: 'Time', link: '/guide/time' },
    ],
  },
  {
    text: 'Interaction',
    items: [
      { text: 'Events and picking', link: '/guide/events' },
      { text: 'Markers, popups, controls', link: '/guide/overlays' },
      { text: 'Panoramas, street level', link: '/guide/streetview' },
      { text: 'Videos and photos in the scene', link: '/guide/video' },
    ],
  },
  {
    text: 'Tools',
    items: [
      { text: 'Performance', link: '/guide/performance' },
      { text: 'Weaker GPUs and phones', link: '/guide/devices' },
      { text: 'On a closed network', link: '/guide/closed-network' },
      { text: 'The viewer', link: '/guide/viewer' },
      { text: 'QGIS plugin', link: '/guide/qgis' },
    ],
  },
  {
    text: 'The project',
    items: [
      { text: 'Architecture', link: '/architecture' },
      { text: 'Develop and release', link: '/guide/develop' },
      { text: 'Roadmap', link: '/guide/roadmap' },
    ],
  },
];

/** The examples by category: the sidebar's groups, in the order of the examples' page */
const examples: [category: string, items: [text: string, slug: string][]][] = [
  [
    'Getting started',
    [
      ['A map', 'basic'],
      ['The globe', 'globe'],
      ['Globe IGN', 'globe-ign'],
      ['Stops on a line (React)', 'stops'],
      ['Camera controls', 'camera-controls'],
      ['Immersive views', 'xr'],
    ],
  ],
  [
    'Basemaps',
    [
      ['Vector basemaps', 'vector'],
      ['The Moon', 'moon'],
      ['Mars', 'mars'],
    ],
  ],
  [
    'Relief and rasters',
    [
      ['Relief and a ground shader', 'relief'],
      ['A shader layer', 'shader-layer'],
      ['A relief of several sources', 'relief-sources'],
      ['Elevations from DTED', 'dted'],
      ['Tiles in MBTiles', 'mbtiles'],
      ['A GeoPackage', 'geopackage'],
      ['NITF images', 'nitf'],
      ['Cloud-Optimized GeoTIFF', 'cog'],
      ['A raster within an area', 'raster-mask'],
      ['A map in time', 'time-series'],
    ],
  ],
  [
    'Data layers',
    [
      ['GeoJSON layers', 'geojson'],
      ['Lambert-93 data', 'lambert93'],
      ['A polar view', 'polar'],
      ['Positions in MGRS', 'mgrs'],
      ['Airspace volumes', 'airspace'],
      ['A tactical situation', 'military'],
      ['Overseas in UTM', 'overseas'],
      ['A Shapefile', 'shapefile'],
      ['Travel times on hover', 'network'],
    ],
  ],
  [
    'Services and access',
    [
      ['Find a building', 'find-building'],
      ['OGC API - Features', 'ogc-features'],
      ['OGC API - Tiles', 'ogc-tiles'],
      ['Vector tiles in another grid', 'ogc-grid'],
      ['Private sources', 'private-sources'],
      ['A closed network', 'closed-network'],
    ],
  ],
  [
    '3D city',
    [
      ['A 3D vector map', 'vector-3d'],
      ['Paris by night', 'vector-night'],
      ['Trees', 'trees'],
      ["An ortho on the city's roofs", 'ortho-city'],
      ['Buildings', 'buildings'],
      ['A WFS followed', 'wfs-tiles'],
    ],
  ],
  [
    '3D Tiles',
    [
      ['3D Tiles', 'tiles3d'],
      ['3D Tiles features', 'tiles3d-features'],
      ['Bâtiments 3D', 'batiments-3d'],
      ['Bâtiments 3D by an attribute', 'batiments-3d-theme'],
      ['An ortho on the roofs', 'ortho-roofs'],
      ['Gaussian splats', 'splats'],
      ['A square of Paris in splats', 'splats-paris'],
    ],
  ],
  [
    'Point clouds',
    [
      ['Point clouds', 'pointcloud'],
      ['An EPT point cloud', 'pointcloud-ept'],
      ['A Potree point cloud', 'pointcloud-potree'],
      ['LiDAR HD over France', 'lidar-hd'],
      ['A virtual point cloud', 'vpc'],
    ],
  ],
  [
    'Models in the scene',
    [
      ['glTF models', 'models'],
      ['Models along paths', 'model-paths'],
      ['A photo thrown onto the scene', 'projected-image'],
      ['A video in the scene', 'video'],
      ["A drone's video", 'drone-video'],
      ['Space Shuttle Discovery', 'smithsonian'],
      ['3D panels', 'panels'],
      ['three.js in the map', 'threejs'],
    ],
  ],
  [
    'Street level',
    [
      ['Panoramas', 'panoramas'],
      ['Panoramax', 'panoramax'],
      ['Panoramax 360°', 'panoramax-360'],
    ],
  ],
  [
    'BIM and indoor',
    [
      ['IFC models', 'ifc'],
      ['A georeferenced BIM scene', 'ifc-scene'],
      ['A section box', 'section-box'],
      ['A BIM building', 'bim'],
      ['Inside a shopping mall', 'mall'],
    ],
  ],
  [
    'Simulations',
    [
      ['Rising water', 'flood'],
      ['Wind', 'wind'],
      ['Wind over France', 'wind-france'],
      ['Wind in the streets', 'wind-streets'],
    ],
  ],
  [
    'Measures and analyses',
    [
      ['Measure', 'measure'],
      ['Elevation profile', 'profile'],
      ['Viewshed', 'viewshed'],
      ['Viewshed on a mesh', 'viewshed-mesh'],
      ['Lines of sight', 'line-of-sight'],
      ["A radar's coverage", 'coverage'],
    ],
  ],
  [
    'Comparing two states',
    [
      ['Swipe', 'swipe'],
      ['Swipe on a mesh', 'swipe-mesh'],
      ['Effects over the frame', 'effects'],
    ],
  ],
  ['Performance', [['Performance report', 'perf-report']]],
];

export default defineConfigWithTheme<ThemeConfig>({
  title: 'Isard',
  description:
    'A WebGPU map engine (WebGL2 where a browser has no WebGPU) for large, interactive data layers: Rust core in WebAssembly, small TypeScript API',
  base,
  cleanUrls: true,
  lastUpdated: true,
  // The examples' pages wide (their live map as wide as the page, a small margin round it), without the outline aside
  transformPageData(page) {
    if (/^examples\/(?!index)/.test(page.relativePath)) {
      page.frontmatter.pageClass ??= 'example-page';
      page.frontmatter.aside ??= false;
    }
  },
  head: [
    ['link', { rel: 'icon', href: `${base}logo.svg`, type: 'image/svg+xml' }],
    ['meta', { name: 'theme-color', content: '#2f6fd1' }],
    // Archivo, its width axis: the home page's titles set wide, as the names on a map
    ['link', { rel: 'preconnect', href: 'https://fonts.googleapis.com' }],
    ['link', { rel: 'preconnect', href: 'https://fonts.gstatic.com', crossorigin: '' }],
    [
      'link',
      {
        rel: 'stylesheet',
        href: 'https://fonts.googleapis.com/css2?family=Archivo:wdth,wght@100..125,400..800&display=swap',
      },
    ],
  ],
  themeConfig: {
    // Read by the theme's components (the architecture diagram's links to the sources)
    repo,
    logo: '/logo.svg',
    nav: [
      { text: 'Guide', link: '/guide/getting-started', activeMatch: '/(guide/(?!web-component)|architecture)' },
      { text: 'React', link: '/react/', activeMatch: '/react/' },
      { text: 'Web component', link: '/guide/web-component', activeMatch: '/guide/web-component' },
      { text: 'Python', link: '/python/', activeMatch: '/python/' },
      { text: 'Mobile', link: '/mobile/', activeMatch: '/mobile/' },
      { text: 'Examples', link: '/examples/', activeMatch: '/examples/' },
      {
        text: 'API',
        activeMatch: '/(api|layers/|reference/)',
        items: [
          { text: 'Overview', link: '/api' },
          { text: 'Layers', link: '/layers/' },
          { text: 'Reference', link: '/reference/' },
        ],
      },
      {
        text: `v${version}`,
        activeMatch: '/changelog',
        items: [
          { text: 'Changelog', link: '/changelog' },
          { text: 'npm', link: `https://www.npmjs.com/package/isard/v/${version}` },
          { text: 'Release notes', link: `${repo}/releases/tag/v${version}` },
        ],
      },
    ],
    sidebar: {
      '/guide/': guide,
      '/architecture': guide,
      '/layers/': [
        {
          text: 'Layers',
          items: [
            { text: 'Overview', link: '/layers/' },
            { text: 'Styling features', link: '/layers/styling' },
            { text: 'Lines, circles, fills', link: '/layers/features' },
            { text: 'Labels', link: '/layers/labels' },
            { text: 'Networks', link: '/layers/networks' },
            { text: 'Buildings', link: '/layers/buildings' },
            { text: 'Volumes: airspace', link: '/layers/volumes' },
            { text: 'Military symbols', link: '/layers/military' },
            { text: 'Ground shaders', link: '/layers/ground' },
            { text: 'Shader layers', link: '/layers/shader' },
            { text: 'Rasters', link: '/layers/rasters' },
            { text: '3D Tiles', link: '/layers/tiles3d' },
            { text: 'glTF models', link: '/layers/models' },
            { text: 'Point clouds', link: '/layers/pointclouds' },
            { text: 'Flows: wind, currents', link: '/layers/flows' },
            { text: 'Custom layers, three.js', link: '/layers/custom' },
          ],
        },
      ],
      '/react/': [
        {
          text: 'Getting started',
          items: [
            { text: 'Introduction', link: '/react/' },
            { text: 'Installation, quick start', link: '/react/getting-started' },
          ],
        },
        {
          text: 'Guide',
          items: [
            { text: 'The map', link: '/react/map' },
            { text: 'Hooks', link: '/react/hooks' },
            { text: 'Layers', link: '/react/layers' },
            { text: 'Markers, popups, panels', link: '/react/overlays' },
            { text: 'Loading data', link: '/react/loading' },
            { text: 'Viewsheds, effects, swipe, section box', link: '/react/effects' },
          ],
        },
        {
          text: 'Apps',
          items: [{ text: 'React Native', link: '/mobile/react-native/' }],
        },
      ],
      '/mobile/': [
        {
          text: 'Mobile',
          items: [{ text: 'The examples on a phone', link: '/mobile/' }],
        },
        {
          text: 'React Native',
          items: [
            { text: 'Introduction', link: '/mobile/react-native/' },
            { text: 'Installation', link: '/mobile/react-native/installation' },
            { text: 'The view', link: '/mobile/react-native/view' },
            { text: 'The whole API', link: '/mobile/react-native/api' },
            { text: "The phone's location", link: '/mobile/react-native/location' },
            { text: 'What crosses the bridge', link: '/mobile/react-native/bridge' },
          ],
        },
      ],
      '/python/': [
        {
          text: 'Python',
          items: [
            { text: 'Introduction', link: '/python/' },
            { text: 'Layers and data', link: '/python/layers' },
            { text: 'Camera and clicks', link: '/python/camera' },
            { text: 'The whole API', link: '/python/api' },
            { text: 'Reference', link: '/python/reference' },
            { text: 'How it works', link: '/python/how-it-works' },
          ],
        },
      ],
      '/reference/': [{ text: 'Reference', link: '/reference/', items: reference }],
      '/examples/': [
        { text: 'All examples', link: '/examples/' },
        ...examples.map(([text, items]) => ({
          text,
          collapsed: false,
          items: items.map(([item, slug]) => ({ text: item, link: `/examples/${slug}` })),
        })),
      ],
    },
    socialLinks: [
      { icon: 'github', link: repo },
      { icon: 'npm', link: 'https://www.npmjs.com/package/isard' },
    ],
    search: { provider: 'local' },
    outline: { level: [2, 3] },
    footer: {
      message: 'MIT licence',
      copyright: "© 2026 Institut National de l'Information Géographique et Forestière",
    },
  },
});
