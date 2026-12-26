/**
 * The Private sources examples' stream: a private stream of the Géoplateforme, the communes of the Métropole Nice Côte
 * d'Azur and their forest (a beta of the IGN, as vector tiles), read with a Géoplateforme account. The account goes in
 * an `Authorization` header (Basic, its login and password): the header the Géoplateforme lets a page of another origin
 * send (CORS).
 */
import type { Style } from 'isard';

/** The Géoplateforme's private streams: the prefix of the URLs the header goes to */
export const PRIVATE = 'https://data.geopf.fr/private/';

/** The communes' tileset (TMS) */
const COMMUNES = `${PRIVATE}tms/1.0.0/beta-ign-poc-mnca-gpcommunes_23-04-2026_tms`;

/** Over the Métropole Nice Côte d'Azur */
export const CENTER: [number, number] = [7.18, 43.9];

/** The forest's color, its least and its most (hectares of forest in a commune) */
const FOREST: [number, string][] = [
  [1700, '#c7e9c0'],
  [21700, '#006d2c'],
];

/** What the panel says once signed in: the stream named only then */
export const SIGNED_IN = 'Signed in: the communes of the Métropole Nice Côte d’Azur, colored by their forest.';

/** The `Authorization` header of a Géoplateforme account: Basic, its login and password in base64 (as UTF-8: `btoa`
 * alone fails past Latin-1) */
export const basic = (login: string, password: string): string =>
  `Basic ${btoa(String.fromCharCode(...new TextEncoder().encode(`${login}:${password}`)))}`;

/** What the Géoplateforme says of the account: undefined when it reads the communes, else why not */
export const refused = async (authorization: string): Promise<string | undefined> => {
  const { status } = await fetch(`${COMMUNES}/metadata.json`, { headers: { Authorization: authorization } });

  if (status === 401) return 'Login or password refused.';
  if (status === 403) return 'This account has no access to this private stream.';

  return status < 400 ? undefined : `The Géoplateforme answered ${status}.`;
};

/** The communes colored by their forest's area, outlined in white */
export const COMMUNES_STYLE: Style = {
  version: 8,
  sources: {
    communes: { type: 'vector', tiles: [`${COMMUNES}/{z}/{x}/{y}.pbf`], minzoom: 8, maxzoom: 18 },
  },
  layers: [
    {
      id: 'forest',
      type: 'fill',
      source: 'communes',
      'source-layer': 'indic_agreggpcommune_temp1_d006',
      paint: {
        'fill-color': ['interpolate', ['linear'], ['coalesce', ['get', 'total_forest'], 0], ...FOREST.flat()],
        'fill-opacity': 0.75,
      },
    },
    {
      id: 'outline',
      type: 'line',
      source: 'communes',
      'source-layer': 'indic_agreggpcommune_temp1_d006',
      paint: { 'line-color': '#ffffff', 'line-width': 1 },
    },
  ],
};
