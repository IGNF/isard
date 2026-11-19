/**
 * A million features pushed by the page (`bun run perf features`): fills, lines or circles over France, given as GeoJSON
 * or as a GeoArrow table (`?kind=fills|lines|circles&input=geojson|geoarrow&count=`), their color a function of a
 * string attribute; in a projected CRS with `&crs=2154` (Lambert-93: the collection's `crs` member, the table's column
 * metadata), as a WFS's or a GeoParquet's in France come, the map reprojecting them. The page times the layer's creation and its first frame and weighs what the layer holds (the JS
 * heap after a collection, the data itself apart), then leaves the map to `perf.ts` to drag.
 */
import {
  type Data,
  Field,
  FixedSizeList,
  Float64,
  List,
  makeData,
  makeVector,
  RecordBatch,
  Schema,
  Struct,
  Table,
  vectorFromArray,
} from 'apache-arrow';
import { GeoMap } from 'isard';
import { getCrs } from 'isard/projections';

const params = new URLSearchParams(location.search);
const kind = params.get('kind') ?? 'fills';
const input = params.get('input') ?? 'geojson';
const count = Number(params.get('count') ?? 1_000_000);
/** The EPSG code of the features' CRS, if not longitudes and latitudes */
const code = params.get('crs');
const crs = code ? getCrs(`EPSG:${code}`) : undefined;

const found = document.getElementById('view');
if (!(found instanceof HTMLDivElement)) throw new Error('#view missing');

const KINDS = ['road', 'river', 'field', 'town'];
const COLORS: Record<string, string> = { road: '#c33', river: '#36c', field: '#6a3', town: '#963' };

/** The cells of a square grid over France, `count` of them: each one's corner and size, degrees */
const side = Math.ceil(Math.sqrt(count));
const [WEST, SOUTH, EAST, NORTH] = [-5, 42, 8, 51];
const step = [(EAST - WEST) / side, (NORTH - SOUTH) / side] as const;
const corner = (i: number): [number, number] => [WEST + (i % side) * step[0], SOUTH + Math.floor(i / side) * step[1]];

/** A position in the features' CRS */
const placed = ([lon, lat]: [number, number]): [number, number] => {
  if (!crs) return [lon, lat];

  const [x = 0, y = 0] = crs.forward([lon, lat]);

  return [x, y];
};

/** Each feature's positions: a square of 80 % of its cell (closed), a line across it, or its center */
const shape = (i: number): [number, number][] => lonLatShape(i).map(placed);

const lonLatShape = (i: number): [number, number][] => {
  const [x, y] = corner(i);
  const [w, h] = [step[0] * 0.8, step[1] * 0.8];

  if (kind === 'fills')
    return [
      [x, y],
      [x + w, y],
      [x + w, y + h],
      [x, y + h],
      [x, y],
    ];
  if (kind === 'lines')
    return [
      [x, y],
      [x + w / 2, y + h],
      [x + w, y],
    ];

  return [[x + w / 2, y + h / 2]];
};

const geoJson = () => ({
  type: 'FeatureCollection' as const,
  ...(code ? { crs: { type: 'name' as const, properties: { name: `urn:ogc:def:crs:EPSG::${code}` } } } : {}),
  features: Array.from({ length: count }, (_, i) => {
    const coordinates = shape(i);
    const properties = { kind: KINDS[i % KINDS.length] ?? '', value: i % 100 };

    if (kind === 'fills')
      return {
        type: 'Feature' as const,
        geometry: { type: 'Polygon' as const, coordinates: [coordinates] },
        properties,
      };
    if (kind === 'lines')
      return { type: 'Feature' as const, geometry: { type: 'LineString' as const, coordinates }, properties };

    return {
      type: 'Feature' as const,
      geometry: { type: 'Point' as const, coordinates: coordinates[0] ?? [0, 0] },
      properties,
    };
  }),
});

/** The same features as a GeoArrow table: interleaved coordinates, `geoarrow.polygon`, `.linestring` or `.point` */
const geoArrow = () => {
  const perFeature = shape(0).length;
  const xy = new Float64Array(count * perFeature * 2);

  for (let i = 0; i < count; i++) xy.set(shape(i).flat(), i * perFeature * 2);

  const coordType = new FixedSizeList(2, new Field('xy', new Float64(), false));
  const coords = makeData({
    type: coordType,
    length: count * perFeature,
    nullCount: 0,
    child: makeData({ type: new Float64(), length: xy.length, data: xy }),
  });
  const offsets = (n: number, each: number) => Int32Array.from({ length: n + 1 }, (_, i) => i * each);
  const line = new List(new Field('vertices', coordType, false));
  const lines = makeData({
    type: line,
    length: count,
    nullCount: 0,
    valueOffsets: offsets(count, perFeature),
    child: coords,
  });
  const polygons = () =>
    makeData({
      type: new List(new Field('rings', line, false)),
      length: count,
      nullCount: 0,
      valueOffsets: offsets(count, 1),
      child: lines,
    });
  const geometries: Record<string, () => Data> = { circles: () => coords, lines: () => lines, fills: polygons };
  const geometry = geometries[kind]?.() ?? coords;
  const extension = { circles: 'geoarrow.point', lines: 'geoarrow.linestring', fills: 'geoarrow.polygon' }[kind] ?? '';
  const kinds = vectorFromArray(Array.from({ length: count }, (_, i) => KINDS[i % KINDS.length] ?? ''));
  const values = makeVector(Float64Array.from({ length: count }, (_, i) => i % 100));
  const fields = [
    new Field(
      'geometry',
      geometry.type,
      false,
      new Map([
        ['ARROW:extension:name', extension],
        ...(code ? [['ARROW:extension:metadata', JSON.stringify({ crs: `EPSG:${code}` })] as [string, string]] : []),
      ]),
    ),
    new Field('kind', kinds.type, false),
    new Field('value', values.type, false),
  ];
  const columns = [geometry, ...kinds.data, ...values.data];

  return new Table(
    new RecordBatch(
      new Schema(fields),
      makeData({ type: new Struct(fields), length: count, nullCount: 0, children: columns }),
    ),
  );
};

const map = await GeoMap.create(found, { basemap: 'none', center: [1.5, 46.5], zoom: 5.5, sky: false });
const collect = () => (globalThis as { gc?: () => void }).gc?.();
const heap = () => {
  collect();
  return (performance as unknown as { memory?: { usedJSHeapSize: number } }).memory?.usedJSHeapSize ?? 0;
};
const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));

await frame();

const empty = heap();
const data = input === 'geoarrow' ? geoArrow() : geoJson();
const withData = heap();
const color = (p: { kind?: unknown }) => COLORS[String(p.kind)] ?? '#000';
const start = performance.now();
const options = { data, color };

if (kind === 'fills') map.addFills(options);
else if (kind === 'lines') map.addLines({ ...options, width: 1.5 });
else map.addCircles({ ...options, radius: 2 });

const addMs = performance.now() - start;

await frame();
await frame();

const firstFrameMs = performance.now() - start;
const layer = heap() - withData;

Object.assign(window, {
  benchMap: map,
  featuresResult: {
    kind,
    input,
    count,
    addMs: Math.round(addMs),
    firstFrameMs: Math.round(firstFrameMs),
    dataMb: Math.round((withData - empty) / 1e6),
    layerMb: Math.round(layer / 1e6),
  },
  // Kept alive, as an application keeps its data: the layer's own memory apart from it
  featuresData: data,
});
