import { existsSync, readFileSync } from 'node:fs';
import { defineConfigWithTheme } from 'vitepress';
import { CATEGORIES, EXAMPLES } from '../examples/catalog.ts';
import type { ThemeConfig } from './theme/theme-config.ts';

/** The API reference, generated from the package's declarations by TypeDoc (`typedoc`, before `vitepress`) */
const referenceSidebar = new URL('../reference/typedoc-sidebar.json', import.meta.url);
const reference = existsSync(referenceSidebar) ? JSON.parse(readFileSync(referenceSidebar, 'utf8')) : [];

/** Where the site is served: `/isard/` on GitHub Pages under the repository's name, `DOCS_BASE` elsewhere (`/` for a
 * private site, served at the root of its own domain) */
const base = process.env.DOCS_BASE || '/isard/';

/** The repository the site links to (its sources, its release notes): `DOCS_REPO` where it is built from another */
const repo = process.env.DOCS_REPO || 'https://github.com/IGNF/isard';

/** The version of the package, shown at the right of the navigation */
const { version } = JSON.parse(
  readFileSync(new URL('../../packages/typescript/package.json', import.meta.url), 'utf8'),
) as {
  version: string;
};

/** The guide's sidebar, by theme: also beside the architecture page */
const guide = [
  {
    text: 'Start',
    items: [
      { text: 'Getting started', link: '/guide/getting-started' },
      { text: 'Concepts', link: '/guide/concepts' },
      { text: 'A map in one object', link: '/guide/map-description' },
      { text: 'Coming from MapLibre', link: '/guide/from-maplibre' },
      { text: 'A web component', link: '/guide/web-component' },
      { text: 'Immersive views', link: '/guide/xr' },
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
      { text: 'Data prepared before the map', link: '/guide/prepare' },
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
      { text: 'The native app', link: '/guide/native' },
      { text: 'QGIS plugin', link: '/guide/qgis' },
    ],
  },
  {
    text: 'The project',
    items: [
      { text: 'Architecture', link: '/architecture' },
      { text: 'Develop and release', link: '/guide/develop' },
      { text: 'A first change', link: '/contribute/' },
      { text: 'Roadmap', link: '/guide/roadmap' },
    ],
  },
];

export default defineConfigWithTheme<ThemeConfig>({
  title: 'Isard',
  description: 'A WebGPU map engine for large, interactive data layers: Rust core in WebAssembly, small TypeScript API',
  base,
  cleanUrls: true,
  lastUpdated: true,
  // The examples' pages wide (their live map as wide as the page, a small margin round it; the gallery's cards across
  // it), without the outline aside
  transformPageData(page) {
    if (page.relativePath.startsWith('examples/')) {
      page.frontmatter.pageClass ??= 'example-page';
      page.frontmatter.aside ??= false;
    }
  },
  head: [
    ['link', { rel: 'icon', href: `${base}logo.svg`, type: 'image/svg+xml' }],
    ['meta', { name: 'theme-color', content: '#2f6fd1' }],
  ],
  themeConfig: {
    // Read by the theme's components (the architecture diagram's links to the sources)
    repo,
    logo: '/logo.svg',
    nav: [
      { text: 'Guide', link: '/guide/getting-started', activeMatch: '/(guide/(?!web-component|qgis)|architecture)' },
      {
        // isard's platforms, of the same rank: TypeScript the guide's
        text: 'Platforms',
        activeMatch: '/(react/|python/|mobile/|guide/(web-component|qgis))',
        items: [
          { text: 'TypeScript', link: '/guide/getting-started' },
          { text: 'React', link: '/react/' },
          { text: 'Web component', link: '/guide/web-component' },
          { text: 'Python', link: '/python/' },
          { text: 'Mobile', link: '/mobile/' },
          { text: 'QGIS', link: '/guide/qgis' },
        ],
      },
      { text: 'Examples', link: '/examples/', activeMatch: '/examples/' },
      { text: 'Sandbox', link: '/sandbox', activeMatch: '/sandbox' },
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
      '/contribute/': [
        {
          text: 'Start here',
          items: [
            { text: 'A first change', link: '/contribute/' },
            { text: 'The life of a tile', link: '/contribute/tile' },
            { text: 'Contributing', link: '/contribute/pull-request' },
          ],
        },
        {
          text: 'By task',
          items: [
            { text: 'Setup', link: '/contribute/setup' },
            { text: 'Editors', link: '/contribute/editors' },
            { text: 'Debugging, and one test', link: '/contribute/debugging' },
            { text: 'Visual tests', link: '/contribute/visual-tests' },
            { text: 'Changing the geodesy', link: '/contribute/geodesy' },
          ],
        },
        {
          text: 'Reference',
          items: [
            { text: 'Trades, and where their code lives', link: '/contribute/domain' },
            { text: 'The API generated from Rust', link: '/contribute/generated-api' },
            { text: 'Architecture decisions, and why', link: '/contribute/decisions' },
            { text: 'The host contract (draft)', link: '/contribute/host-contract' },
          ],
        },
      ],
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
      ],
      '/mobile/': [
        {
          text: 'Mobile',
          items: [{ text: 'The examples on a phone', link: '/mobile/' }],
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
        ...CATEGORIES.map((category) => ({
          text: category,
          collapsed: false,
          items: EXAMPLES.filter((e) => e.category === category).map(({ title, slug }) => ({
            text: slug === 'stops' ? `${title} (React)` : title,
            link: `/examples/${slug}`,
          })),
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
