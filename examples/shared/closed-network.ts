/** On a closed network: the map's requests kept on the network's servers (`setAllowedOrigins`), its style, sprite and
 * fonts gathered by `npx isard-assets` into a folder of its own. Here that folder is served from isard-data (jsDelivr),
 * standing for the network's file server, and the Géoplateforme stands for its tile server; OpenStreetMap's tiles,
 * off the network, are refused */

/** The folder of `isard-assets`: PLAN IGN's style, its sprite and its fonts, the style taking them from there */
export const ASSETS = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v7/closed-network/';

/** The network's servers: its files' and its tiles' (the page's own is always allowed) */
export const ALLOWED = ['https://cdn.jsdelivr.net', 'https://data.geopf.fr'];

/** PLAN IGN's style from the folder, and the fonts of the labels */
export const STYLE = `${ASSETS}styles/standard.json`;
export const GLYPHS = `${ASSETS}fonts/{fontstack}/{range}.pbf`;

/** Off the network: OpenStreetMap's tiles, asked for and refused */
export const OUTSIDE = 'https://tile.openstreetmap.org/{z}/{x}/{y}.png';

/** Notre-Dame and the Île de la Cité */
export const CAMERA = { center: [2.3488, 48.8534] as [number, number], zoom: 15.5 };

/** The hosts refused so far, how many requests each, as a line */
export const refusedLine = (refused: Map<string, number>): string =>
  refused.size === 0
    ? 'Nothing refused yet'
    : `Refused: ${[...refused].map(([host, count]) => `${host} (${count})`).join(', ')}`;
