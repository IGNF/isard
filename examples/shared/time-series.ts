/** The IGN's orthophotos through the decades over Marne-la-Vallée: the fields of the 1950s, Disneyland Paris opened in
 * 1992, the town of Val d'Europe around it */
import type { RasterOptions } from 'isard';

/** Val d'Europe and the park, from above */
export const CAMERA = { center: [2.787, 48.868] as [number, number], zoom: 14, pitch: 0, bearing: 0 };

/** The series: the year each period starts, its layer, its style and the format the Géoplateforme serves it in (the
 * historical periods of 1965-1980 and 1980-1995 cover little of the place) */
export const PERIODS: { year: number; name: string; layer: string; style: string; format: string }[] = [
  { year: 1950, name: '1950-1965', layer: 'ORTHOIMAGERY.ORTHOPHOTOS.1950-1965', style: 'normal', format: 'image/png' },
  { year: 2000, name: '2000-2005', layer: 'ORTHOIMAGERY.ORTHOPHOTOS2000-2005', style: 'normal', format: 'image/jpeg' },
  { year: 2006, name: '2006-2010', layer: 'ORTHOIMAGERY.ORTHOPHOTOS2006-2010', style: 'normal', format: 'image/jpeg' },
  { year: 2011, name: '2011-2015', layer: 'ORTHOIMAGERY.ORTHOPHOTOS2011-2015', style: 'normal', format: 'image/jpeg' },
  { year: 2016, name: '2016-2020', layer: 'ORTHOIMAGERY.ORTHOPHOTOS2016-2020', style: 'normal', format: 'image/jpeg' },
  { year: 2021, name: '2021-2023', layer: 'ORTHOIMAGERY.ORTHOPHOTOS2021-2023', style: 'normal', format: 'image/jpeg' },
  { year: 2024, name: 'today', layer: 'ORTHOIMAGERY.ORTHOPHOTOS', style: 'normal', format: 'image/jpeg' },
];

const yearOf = (time: Date | number) => new Date(time).getUTCFullYear();

/** The period a time falls in (the first, before them all) */
export const periodOf = (time: Date | number) =>
  PERIODS.reduce(
    (found, p) => (p.year <= yearOf(time) ? p : found),
    PERIODS[0] ?? { year: 0, name: '', layer: '', style: '', format: '' },
  );

/** The clock's steps: the start of each period, each shown in turn (none of the place's photos between 1965 and 2000:
 * at a speed, 25 years of nothing, then six periods in twelve years) */
export const STEPS: number[] = PERIODS.map((p) => Date.UTC(p.year, 0, 1));

/** The first period's start, the map's time at first */
export const START = STEPS[0] ?? Date.UTC(1950, 0, 1);

/** Milliseconds of the page each period is shown */
export const HOLD = 2000;

/** The orthophotos of the period the map's time falls in: `{time}` its layer, style and format (credit the IGN) */
export const ORTHOS: RasterOptions = {
  url:
    'https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&TILEMATRIXSET=PM' +
    '&LAYER={time}&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}',
  maxZoom: 18,
  time: {
    times: STEPS,
    format: (time) => {
      const { layer, style, format } = periodOf(time);

      return `${layer}&STYLE=${style}&FORMAT=${format}`;
    },
  },
};

/** The time control's label: the period shown, and the year */
export const label = (time: Date) => `${yearOf(time)} · orthophotos ${periodOf(time).name}`;

/** `ORTHOS.time.format` as an expression run in the page (React Native: the app's functions answer later) */
export const FORMAT_JS = `(time) => {
  const periods = ${JSON.stringify(PERIODS.map(({ year, layer, style, format }) => [year, layer, style, format]))};
  const [, layer, style, format] = periods.filter(([year]) => year <= time.getUTCFullYear()).pop() ?? periods[0];
  return layer + '&STYLE=' + style + '&FORMAT=' + format;
}`;
