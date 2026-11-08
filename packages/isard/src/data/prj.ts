/**
 * The CRS of a WKT definition (a Shapefile's `.prj`, OGC or ESRI flavour): its EPSG code when it names one, else a
 * Lambert Conformal Conic, a Transverse Mercator or Web Mercator made from its parameters, else longitudes and
 * latitudes for a geographic CRS.
 */
import { type Crs, type CrsLike, epsgCode, lambertConformalConic, transverseMercator } from './crs.ts';

/** A WKT node: its keyword and its values (strings, numbers, nodes) */
interface WktNode {
  keyword: string;
  values: (string | number | WktNode)[];
}

const isNode = (value: unknown): value is WktNode =>
  typeof value === 'object' && value !== null && 'keyword' in value && 'values' in value;

/** The tree of a WKT text; undefined if it does not parse */
const parseWkt = (text: string): WktNode | undefined => {
  const tokens = text.match(/"(?:[^"]|"")*"|[A-Za-z_][A-Za-z0-9_]*|-?[\d.]+(?:[eE][-+]?\d+)?|[[\](),]/g) ?? [];
  let at = 0;
  const node = (): WktNode | undefined => {
    const keyword = tokens[at++];
    const open = tokens[at++];

    if (keyword === undefined || (open !== '[' && open !== '(')) return undefined;

    const values: WktNode['values'] = [];

    while (at < tokens.length) {
      const token = tokens[at] ?? '';

      if (token === ']' || token === ')') {
        at++;

        return { keyword: keyword.toUpperCase(), values };
      }
      if (token === ',') {
        at++;
      } else if (token.startsWith('"')) {
        values.push(token.slice(1, -1).replace(/""/g, '"'));
        at++;
      } else if (/^-?[\d.]/.test(token)) {
        values.push(Number(token));
        at++;
      } else if (tokens[at + 1] === '[' || tokens[at + 1] === '(') {
        const child = node();

        if (!child) return undefined;
        values.push(child);
      } else {
        // A bare word (AXIS["Easting", EAST])
        values.push(token);
        at++;
      }
    }

    return undefined;
  };

  return node();
};

const children = (node: WktNode, keyword: string): WktNode[] =>
  node.values.filter((v): v is WktNode => isNode(v) && v.keyword === keyword);

/** The EPSG code of a node's own AUTHORITY (or ID) */
const authority = (node: WktNode): number | undefined => {
  const id = [...children(node, 'AUTHORITY'), ...children(node, 'ID')][0];
  const [name, code] = id?.values ?? [];

  return name === 'EPSG' && code !== undefined && Number.isFinite(Number(code)) ? Number(code) : undefined;
};

const isGeographicNode = (node: WktNode) => node.keyword === 'GEOGCS' || node.keyword === 'GEOGCRS';

/** Whether a geographic CRS's first axis is its latitude (`AXIS["Geodetic latitude", NORTH]` first) */
const latitudeFirst = (node: WktNode): boolean => {
  const [first] = children(node, 'AXIS');

  return first !== undefined && /lat|north/i.test(`${first.values[0]} ${first.values[1]}`);
};

/** Longitudes and latitudes written latitude first */
const LAT_LON: Crs = { forward: ([lon, lat]) => [lat, lon], inverse: ([lat, lon]) => [lon, lat] };

/** A name lowered, its separators gone: `Lambert_Conformal_Conic_2SP`, `lambert conformal conic` alike */
const key = (name: unknown) =>
  String(name)
    .toLowerCase()
    .replace(/[^a-z0-9]/g, '');

/** The CRS of a `.prj` or any WKT CRS; undefined for one it cannot place (`registerCrs` names it then) */
export const crsOfWkt = (wkt: string): CrsLike | undefined => {
  const root = parseWkt(wkt.trim());

  if (!root) return undefined;

  const code = authority(root);

  // Longitudes and latitudes written latitude first (a WFS's output in EPSG:4326, as its axes say)
  if (code !== undefined && isGeographicNode(root) && latitudeFirst(root)) return LAT_LON;
  if (code !== undefined) return `EPSG:${code}`;

  const name = root.values[0];
  // A name as an EPSG one, or the IGN's and ESRI's names of Lambert-93
  const named = typeof name === 'string' ? epsgCode(name) : undefined;

  if (named !== undefined) return `EPSG:${named}`;
  if (typeof name === 'string' && /lambert.?93/i.test(name)) return 'EPSG:2154';
  if (isGeographicNode(root)) return latitudeFirst(root) ? LAT_LON : 'EPSG:4326';
  if (root.keyword !== 'PROJCS' && root.keyword !== 'PROJCRS') return undefined;

  const parameters = new Map(children(root, 'PARAMETER').map((p) => [key(p.values[0]), Number(p.values[1])] as const));
  const parameter = (...names: string[]) =>
    names.map((n) => parameters.get(n)).find((v): v is number => v !== undefined && Number.isFinite(v));
  const spheroid = children(root, 'GEOGCS')
    .flatMap((g) => children(g, 'DATUM'))
    .flatMap((d) => children(d, 'SPHEROID'))[0];
  const [a, inverse] = [Number(spheroid?.values[1]), Number(spheroid?.values[2])];
  const ellipsoid: [number, number] | undefined = Number.isFinite(a) && inverse > 0 ? [a, 1 / inverse] : undefined;
  const method = key(children(root, 'PROJECTION')[0]?.values[0]);
  const meridian = children(root, 'GEOGCS').flatMap((g) => children(g, 'PRIMEM'))[0]?.values[1];

  // A prime meridian other than Greenwich's (the NTF's Paris), or a scale the made CRSs do not take: left to
  // `registerCrs`
  if (meridian !== undefined && meridian !== 0) return undefined;
  const x0 = parameter('falseeasting') ?? 0;
  const y0 = parameter('falsenorthing') ?? 0;
  const lon0 = parameter('centralmeridian', 'longitudeofcenter', 'longitudeoforigin') ?? 0;
  const lat0 = parameter('latitudeoforigin', 'latitudeofcenter') ?? 0;

  if (method.startsWith('lambertconformalconic') && (parameter('scalefactor') ?? 1) === 1) {
    const lat1 = parameter('standardparallel1') ?? lat0;

    return lambertConformalConic({
      ...(ellipsoid ? { ellipsoid } : {}),
      lat0,
      lon0,
      lat1,
      lat2: parameter('standardparallel2') ?? lat1,
      x0,
      y0,
    });
  }
  if (method === 'transversemercator' && lat0 === 0) {
    return transverseMercator({
      ...(ellipsoid ? { ellipsoid } : {}),
      lon0,
      k0: parameter('scalefactor') ?? 1,
      x0,
      y0,
    });
  }
  if (method.startsWith('mercatorauxiliarysphere') || method.startsWith('popularvisualisation')) return 'EPSG:3857';

  return undefined;
};
