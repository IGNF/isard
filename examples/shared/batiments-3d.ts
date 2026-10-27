/** Bâtiments 3D's examples (TypeScript and React): a building's BD TOPO attributes, as rows and as a table; the
 * labels shown */

import type { StyleLayer } from 'isard';

/** The style's labels but its points of interest (shops, restaurants, services: OpenFreeMap Liberty's `poi_r1`,
 * `poi_r7`, `poi_r20`): the streets, places, water and the stations kept */
export const publicLabels = (layer: StyleLayer): boolean => !/^poi_r\d+$/.test(layer.id);

/** The attributes shown, by their BD TOPO name: what a building is used for, its height, storeys, dwellings, age */
const SHOWN: [name: string, label: string][] = [
  ['usage_1', 'Use'],
  ['usage_2', 'Also'],
  ['nature', 'Kind'],
  ['hauteur', 'Height (m)'],
  ['nombre_d_etages', 'Storeys'],
  ['nombre_de_logements', 'Dwellings'],
  ['date_d_apparition', 'Built'],
  ['identifiants_rnb', 'RNB'],
  ['cleabs', 'BD TOPO'],
];

/** A row: its label, its value, a link (the RNB id to the national building register) */
export interface BuildingRow {
  label: string;
  value: string;
  href?: string;
}

/** A building's attributes it has of `SHOWN` */
export const buildingRows = (properties: Record<string, unknown>): BuildingRow[] =>
  SHOWN.flatMap(([name, label]) => {
    const value = properties[name];

    if (value === null || value === undefined || value === '') return [];

    const text = name === 'date_d_apparition' ? String(value).slice(0, 4) : String(value);

    return name === 'identifiants_rnb'
      ? [{ label, value: text, href: `https://rnb.beta.gouv.fr/carte?q=${encodeURIComponent(text)}` }]
      : [{ label, value: text }];
  });

/** A building's attributes as a table (`buildingRows`) */
export const buildingTable = (properties: Record<string, unknown>): HTMLTableElement => {
  const table = document.createElement('table');

  buildingRows(properties).forEach(({ label, value, href }) => {
    const row = table.insertRow();
    const [key, cell] = [row.insertCell(), row.insertCell()];

    key.textContent = label;
    if (!href) {
      cell.textContent = value;

      return;
    }

    const link = document.createElement('a');

    link.href = href;
    link.target = '_blank';
    link.textContent = value;
    cell.append(link);
  });

  return table;
};
