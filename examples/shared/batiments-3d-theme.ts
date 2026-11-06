/** Bâtiments 3D by an attribute (TypeScript and React): each building colored by its use, its height or its age (its
 * BD TOPO attributes), a legend of the classes */

/** A theme: its name, each building's color from its attributes, its classes as a legend */
export interface Theme {
  label: string;
  color: (properties: Record<string, unknown>) => string;
  legend: [label: string, color: string][];
}

/** A building whose attribute is missing: a grey, never the layer's color */
const UNKNOWN = '#bdbdbd';

/** Classes of a number: up to (excluded), their label and color, the highest last */
const classes = (
  value: (p: Record<string, unknown>) => unknown,
  list: [upTo: number, label: string, color: string][],
) => ({
  color: (properties: Record<string, unknown>): string => {
    const v = value(properties);

    return typeof v === 'number' && Number.isFinite(v) ? (list.find(([upTo]) => v < upTo)?.[2] ?? UNKNOWN) : UNKNOWN;
  },
  legend: [...list.map(([, label, color]): [string, string] => [label, color]), ['unknown', UNKNOWN]] as [
    string,
    string,
  ][],
});

/** The BD TOPO's uses (`usage_1`) and their colors */
const USES: [use: string, color: string][] = [
  ['Résidentiel', '#f4c95d'],
  ['Commercial et services', '#e4572e'],
  ['Industriel', '#4c6085'],
  ['Religieux', '#39a0ed'],
  ['Sportif', '#13c4a3'],
  ['Annexe', '#8fbc8f'],
];

/** The year of a date (`date_d_apparition`: 1850-01-01) */
const year = (p: Record<string, unknown>) => {
  const date = p.date_d_apparition;

  return typeof date === 'string' ? Number.parseInt(date.slice(0, 4), 10) : undefined;
};

export const THEMES: Record<'use' | 'height' | 'age', Theme> = {
  use: {
    label: 'Use',
    color: (p) => USES.find(([use]) => use === p.usage_1)?.[1] ?? UNKNOWN,
    legend: [...USES, ['other, unknown', UNKNOWN]],
  },
  height: {
    label: 'Height',
    ...classes(
      (p) => p.hauteur,
      [
        [6, '< 6 m', '#fde725'],
        [12, '6–12 m', '#7ad151'],
        [20, '12–20 m', '#22a884'],
        [35, '20–35 m', '#2a788e'],
        [Number.POSITIVE_INFINITY, '≥ 35 m', '#414487'],
      ],
    ),
  },
  age: {
    label: 'Age',
    ...classes(year, [
      [1900, 'before 1900', '#7f2704'],
      [1946, '1900–1945', '#d94801'],
      [1976, '1946–1975', '#fd8d3c'],
      [2001, '1976–2000', '#fdd0a2'],
      [Number.POSITIVE_INFINITY, 'since 2001', '#c6dbef'],
    ]),
  },
};

export type ThemeName = keyof typeof THEMES;

export const isTheme = (name: string): name is ThemeName => name in THEMES;
