/**
 * Point clouds: a COPC file (Cloud Optimized Point Cloud: LAZ 1.4 with an octree, read by HTTP range requests, as the
 * IGN distributes LiDAR HD), many of them (a survey cut in tiles, opened as the camera moves: `files`, or a Virtual
 * Point Cloud listing them, `.vpc`) or a 3D Tiles point cloud (`.pnts`, glTF points). The
 * COPC file's CRS comes from its WKT (built-in CRSs, or registered ones: `registerCrs`) or the `crs` option; altitudes
 * in NGF-IGN69 (Lambert-93, the CC zones) are raised by the RAF20 geoid height onto the ellipsoid of the relief and
 * the 3D Tiles.
 */
import { type Crs, type CrsLike, epsgCode, getCrs } from '../data/crs.ts';
import type { GeoMap } from '../map.ts';
import type { LayerHost, LonLat, Placement } from '../types.ts';
import { parseColor, type Ramp, rampTexels } from '../util/color.ts';
import { fetchOk } from '../util/fetch.ts';
import type {
  Engine,
  PointCloudCrs,
  PointCloudInfo,
  PointCloudPoint,
  PointCloudStats,
  Tiles3dStats,
} from '../wasm/isard_webgpu.js';
import type { Feature } from './features.ts';
import { Layer } from './layers.ts';

/** What the points are colored by */
export type PointColor = 'rgb' | 'classification' | 'elevation' | 'intensity';

/** The look of a class of points */
export interface ClassStyle {
  /** CSS color */
  color?: string;
  /** false hides the class */
  visible?: boolean;
}

export interface PointCloudStyle {
  /** By RGB (files with colors), class (the ASPRS palette, `classifications`), altitude (`elevationRamp` over
   * `elevationRange`) or intensity (grey over `intensityRange`). Default: RGB when the file has colors, else class */
  colorBy?: PointColor;
  /** CSS pixels: the size of the points, or the smallest with `sizeMode: 'adaptive'` (default 2) */
  pointSize: number;
  /** CSS pixels: the largest adaptive size (default 4) */
  maxPointSize: number;
  /** `'adaptive'` (default): the spacing of the points of the finest level drawn there, at their distance (the
   * nearer, the larger, no gap); `'fixed'`: `pointSize` everywhere */
  sizeMode: 'adaptive' | 'fixed';
  /** `'circle'` (default) or `'square'` */
  shape: 'circle' | 'square';
  /** Eye-Dome Lighting: points shaded by the depth of their neighbours on screen, their relief read without normals
   * nor colors (default false; `strength` 1, `radius` 1.4 CSS pixels) */
  edl: boolean | { strength?: number; radius?: number };
  /** Colors and visibility by class code, over the defaults (ASPRS, and IGN's LiDAR HD classes 64 to 67; the noise
   * 7 and 18 and the artefacts 65 hidden): `{ 2: { color: '#a0522d' }, 66: { visible: false } }` */
  classifications: Record<number, ClassStyle>;
  /** Altitudes (metres, the file's vertical datum) mapped onto the ramp; default the file's lowest and highest */
  elevationRange?: [min: number, max: number];
  /** Colors from the lowest altitude (0) to the highest (1) */
  elevationRamp: Ramp;
  /** Intensities mapped from black to white; default the bulk of the first node's (2nd to 98th percentile) */
  intensityRange?: [min: number, max: number];
  /** CSS pixels: a node is refined while the spacing of its points covers more on screen (default 1.5; lower is finer
   * and heavier). For 3D Tiles, their screen-space error (default 16) */
  maxScreenSpaceError: number;
  /** Points drawn at most, the nearest and the coarsest first (default 3 000 000) */
  pointBudget: number;
}

/** A file of a point cloud cut in tiles: its URL (COPC) and its box (west, south, east, north, degrees) */
export interface PointCloudFile {
  url: string;
  bbox: [west: number, south: number, east: number, north: number];
}

/** The files of a point cloud cut in tiles over a box (the view's; `center` the camera's): `PointCloudOptions.files` */
export type PointCloudFiles = (
  bbox: [west: number, south: number, east: number, north: number],
  options: { center: LonLat; signal: AbortSignal },
) => Promise<PointCloudFile[]>;

/**
 * A Virtual Point Cloud (VPC, as PDAL wrench and QGIS write it): a STAC ItemCollection of COPC files, each with its box
 * (degrees: west, south, east, north, or west, south, bottom, east, north, top) and its file (the asset `data`, else
 * the first; relative to the VPC). `vpcFiles` reads it
 */
export interface VirtualPointCloud {
  type: 'FeatureCollection';
  features: { bbox?: number[]; assets: Record<string, { href: string }> }[];
}

export interface PointCloudOptions extends Partial<PointCloudStyle>, Placement {
  /** A COPC file (`.copc.laz`), an EPT (its `ept.json`: its nodes' LAZ files beside it), a Potree 2.0 (its
   * `metadata.json`, `hierarchy.bin` and `octree.bin` beside it), a Potree 1.x (its `cloud.js`), a Virtual Point Cloud of
   * COPC files (`.vpc`: its files over the view opened as with `files`, from zoom 0 unless `minZoom`) or a 3D Tiles
   * `tileset.json` of points; or `files` */
  url?: string;
  /** A COPC point cloud cut in tiles (the IGN's LiDAR HD: `lidarHd()`): its files over the view, asked again each
   * time the camera stops; those nearest the center open (`maxFiles` at most), traversed as one, the others closed */
  files?: PointCloudFiles;
  /** With `files`: no file open under this zoom (default 14; 0 for a VPC) */
  minZoom?: number;
  /** With `files`: files open at most, the nearest the center (default 36) */
  maxFiles?: number;
  /** Default: `'ept'` for an `ept.json`, `'potree'` for a `metadata.json` or a `cloud.js`, `'3dtiles'` for another `.json` URL, else
   * `'copc'` */
  format?: 'copc' | 'ept' | 'potree' | '3dtiles';
  /** The CRS of a COPC file without a WKT, or whose CRS is not built in (`proj4('EPSG:2992')`) */
  crs?: CrsLike;
  /** Its altitudes are above the geoid (NGF-IGN69), raised by the RAF20 geoid height; default for Lambert-93 and the
   * CC zones */
  geoid?: boolean;
  /** Metres of a unit of z; default the vertical unit of the WKT (a US survey foot…), else that of x and y */
  verticalScale?: number;
  /** Metres added to its altitudes where it stands (after `verticalScale` and the geoid; default 0): a scan not
   * georeferenced set on the ground, its floor's altitude taken away (`-2.5` for a floor at 2.5 m). Its colors by
   * altitude (`elevationRange`) and `pointCloudInfo`'s altitudes stay the file's */
  verticalOffset?: number;
  /** Requests a second at most: 8 by default for the Géoplateforme (data.geopf.fr allows 10), no limit elsewhere */
  requestsPerSecond?: number;
}

/** Requests a second to the Géoplateforme (it allows 10) */
const GEOPLATEFORME_RATE = 8;

/** The default classes: ASPRS LAS 1.4, then IGN's LiDAR HD (64 permanent structures, 65 artefacts, 66 virtual points,
 * 67 miscellaneous buildings) */
export const CLASSIFICATIONS: Readonly<Record<number, Readonly<Required<ClassStyle>>>> = {
  0: { color: '#a6a6a6', visible: true },
  1: { color: '#c8c8c8', visible: true },
  2: { color: '#b08458', visible: true },
  3: { color: '#9ccc65', visible: true },
  4: { color: '#5aa83f', visible: true },
  5: { color: '#2e7d32', visible: true },
  6: { color: '#e57352', visible: true },
  7: { color: '#ff00ff', visible: false },
  8: { color: '#ff0000', visible: true },
  9: { color: '#3d8fd6', visible: true },
  10: { color: '#8e6bb0', visible: true },
  11: { color: '#7a7a7a', visible: true },
  12: { color: '#ffe680', visible: true },
  13: { color: '#ffff00', visible: true },
  14: { color: '#ffc800', visible: true },
  15: { color: '#c89600', visible: true },
  16: { color: '#ff9632', visible: true },
  17: { color: '#b48cc8', visible: true },
  18: { color: '#ff00ff', visible: false },
  64: { color: '#8c6e5a', visible: true },
  65: { color: '#ff00ff', visible: false },
  66: { color: '#5a6ec8', visible: true },
  67: { color: '#e6966e', visible: true },
};

/** The default ramp of the altitudes, low to high */
export const ELEVATION_RAMP: Ramp = [
  [0, '#2b83ba'],
  [0.25, '#abdda4'],
  [0.5, '#ffffbf'],
  [0.75, '#fdae61'],
  [1, '#d7191c'],
];

/** The colors of the 256 classes (RGBA, alpha 0 hides one) */
export const classPalette = (overrides: Record<number, ClassStyle> = {}): Uint8Array => {
  const out = new Uint8Array(256 * 4);

  for (let code = 0; code < 256; code += 1) {
    const base = CLASSIFICATIONS[code] ?? { color: '#c8c8c8', visible: true };
    const own = overrides[code] ?? {};
    const [r = 0, g = 0, b = 0] = parseColor(own.color ?? base.color);

    out.set([r * 255, g * 255, b * 255, (own.visible ?? base.visible) ? 255 : 0], code * 4);
  }

  return out;
};

/** The section of a WKT opening with one of `keywords` (`PROJCS[…]`), from its keyword to its closing bracket */
const section = (wkt: string, keywords: string[]): string | undefined => {
  for (const keyword of keywords) {
    const start = wkt.indexOf(`${keyword}[`);

    if (start < 0) continue;

    let depth = 0;

    for (let i = start + keyword.length; i < wkt.length; i += 1) {
      if (wkt[i] === '[') depth += 1;
      else if (wkt[i] === ']' && --depth === 0) return wkt.slice(start, i + 1);
    }
  }

  return undefined;
};

/** The EPSG code a WKT section ends with (its own `AUTHORITY`, or `ID` in WKT2), the last of its nested ones */
const lastCode = (part: string): number | undefined => {
  const codes = [...part.matchAll(/(?:AUTHORITY|ID)\[\s*"EPSG"\s*,\s*"?(\d+)"?\s*\]/g)];
  const last = codes.at(-1)?.[1];

  return last === undefined ? undefined : Number(last);
};

/** The factor of the last `UNIT` (`LENGTHUNIT` in WKT2) of a WKT section */
const lastUnit = (part: string | undefined): number | undefined => {
  const units = [...(part ?? '').matchAll(/(?:LENGTH)?UNIT\[\s*"[^"]*"\s*,\s*([\d.eE+-]+)/g)];
  const factor = Number(units.at(-1)?.[1]);

  return Number.isFinite(factor) && factor > 0 ? factor : undefined;
};

/** The EPSG code of a proj4 definition (a Potree's `projection`): `+init=epsg:N`, a UTM zone on WGS84, Lambert-93 */
const proj4Code = (proj4: string): number | undefined => {
  const init = /\+init=epsg:(\d+)/i.exec(proj4)?.[1];

  if (init !== undefined) return Number(init);

  const zone = /\+proj=utm\b.*?\+zone=(\d+)/.exec(proj4)?.[1];

  if (zone !== undefined) return (/\+south\b/.test(proj4) ? 32700 : 32600) + Number(zone);

  const lambert93 = ['+proj=lcc', '+lat_1=49', '+lat_2=44', '+lat_0=46.5', '+lon_0=3', '+x_0=700000', '+y_0=6600000'];

  return lambert93.every((p) => proj4.includes(p)) ? 2154 : undefined;
};

/** What a WKT says of a CRS: its EPSG code (projected first), the metres of a unit of z */
export const wktCrs = (wkt: string): { code: number | undefined; verticalScale: number | undefined } => {
  const projected = section(wkt, ['PROJCS', 'PROJCRS']);
  const geographic = section(wkt, ['GEOGCS', 'GEOGCRS']);
  const code =
    lastCode(projected ?? geographic ?? '') ??
    (/Lambert[- ]93/i.test(wkt) ? 2154 : undefined) ??
    (/^\s*\+proj=/.test(wkt) ? proj4Code(wkt) : undefined) ??
    epsgCode(wkt.trim());
  const vertical = section(wkt, ['VERT_CS', 'VERTCRS']);
  const verticalScale = lastUnit(vertical ?? projected);

  return { code, verticalScale };
};

/** Whether the altitudes of a CRS are NGF-IGN69 by default: Lambert-93 and the CC zones */
const FRENCH = (code: number | undefined) => code === 2154 || (code !== undefined && code >= 3942 && code <= 3950);

/** The CRS of a COPC file for the engine, from its WKT and the options */
export const pointCloudCrs = (
  wkt: string | undefined,
  options: Pick<PointCloudOptions, 'crs' | 'geoid' | 'verticalScale' | 'verticalOffset'>,
): PointCloudCrs => {
  const parsed = wkt ? wktCrs(wkt) : { code: undefined, verticalScale: undefined };
  const crs = ((): Crs => {
    if (options.crs !== undefined) return getCrs(options.crs);

    const code = parsed.code;

    if (code === undefined) throw new Error('isard: the file names no CRS: give it as `crs`');
    try {
      return getCrs(`EPSG:${code}`);
    } catch {
      throw new Error(
        `isard: the CRS of the file, EPSG:${code}, is not built in: give it as \`crs\` (proj4('EPSG:${code}'))`,
      );
    }
  })();
  const code = typeof options.crs === 'string' ? (epsgCode(options.crs) ?? parsed.code) : parsed.code;
  const inverse = (xy: Float64Array) => {
    const out = new Float64Array(xy.length);

    for (let i = 0; i + 1 < xy.length; i += 2) {
      const [lon = Number.NaN, lat = Number.NaN] = crs.inverse([xy[i] as number, xy[i + 1] as number]);

      out[i] = lon;
      out[i + 1] = lat;
    }

    return out;
  };

  return {
    inverse,
    geoid: options.geoid ?? (FRENCH(code) || /IGN69|NGF/.test(wkt ?? '')),
    verticalScale: options.verticalScale ?? parsed.verticalScale ?? 1,
    verticalOffset: options.verticalOffset ?? 0,
  };
};

/** The style numbers of the engine (`setPointCloudStyle`) */
const styleNumbers = (s: PointCloudStyle, rate: number): Float64Array => {
  const colors: PointColor[] = ['rgb', 'classification', 'elevation', 'intensity'];
  const edl: { strength?: number; radius?: number } | undefined = s.edl === true ? {} : s.edl || undefined;
  const [emin = Number.NaN, emax = Number.NaN] = s.elevationRange ?? [];
  const [imin = Number.NaN, imax = Number.NaN] = s.intensityRange ?? [];

  return Float64Array.of(
    s.colorBy ? colors.indexOf(s.colorBy) : -1,
    s.pointSize,
    s.maxPointSize,
    s.sizeMode === 'fixed' ? 0 : 1,
    s.shape === 'square' ? 0 : 1,
    edl ? (edl.strength ?? 1) : 0,
    edl?.radius ?? 1.4,
    emin,
    emax,
    imin,
    imax,
    s.maxScreenSpaceError,
    s.pointBudget,
    rate,
  );
};

/** A URL against the page: the decoding workers fetch it, and a relative URL would be theirs */
const absolute = (url: string): string => {
  const base = typeof document === 'undefined' ? undefined : document.baseURI;

  return base ? new URL(url, base).href : url;
};

/** The format of a point cloud's URL: an EPT's `ept.json`, a Potree's `metadata.json` (2.0) or `cloud.js` (1.x), a 3D Tiles `tileset.json`
 * (any other JSON), else COPC */
const formatOf = (url: string): 'copc' | 'ept' | 'potree' | '3dtiles' => {
  if (/(?:^|\/)ept\.json(?:[?#]|$)/i.test(url)) return 'ept';
  if (/(?:^|\/)(?:metadata\.json|cloud\.js)(?:[?#]|$)/i.test(url)) return 'potree';

  return /\.json(?:[?#]|$)/i.test(url) ? '3dtiles' : 'copc';
};

/** A point cloud (`GeoMap.addPointCloud`): COPC, EPT, Potree (1.x, 2.0) or 3D Tiles points; `pickFeature` gives a COPC, EPT
 * or Potree point's attributes */
export class PointCloudLayer extends Layer {
  /** Its file; undefined for a cloud cut in tiles (`files`) */
  readonly url: string | undefined;
  readonly format: 'copc' | 'ept' | 'potree' | '3dtiles';
  private style: PointCloudStyle;
  /** @internal Its options, the `files` of a VPC read from its URL */
  readonly options: PointCloudOptions;
  /** The files open, the first opened first */
  private files: string[];

  /** @internal */
  constructor(map: LayerHost, options: PointCloudOptions) {
    super(map);
    if (options.url === undefined && !options.files) throw new Error('isard: a point cloud wants `url` or `files`');

    const vpc = /\.vpc(?:[?#]|$)/i.test(options.url ?? '');

    this.url = options.url === undefined ? undefined : absolute(options.url);
    this.files = this.url === undefined || vpc ? [] : [this.url];
    this.format = options.format ?? formatOf(options.url ?? '');
    this.options = this.url !== undefined && vpc ? { minZoom: 0, ...options, files: vpcFiles(this.url) } : options;

    const tiles = this.format === '3dtiles';

    this.style = {
      ...(options.colorBy ? { colorBy: options.colorBy } : {}),
      pointSize: options.pointSize ?? 2,
      maxPointSize: options.maxPointSize ?? 4,
      sizeMode: options.sizeMode ?? 'adaptive',
      shape: options.shape ?? 'circle',
      edl: options.edl ?? false,
      classifications: options.classifications ?? {},
      ...(options.elevationRange ? { elevationRange: options.elevationRange } : {}),
      elevationRamp: options.elevationRamp ?? ELEVATION_RAMP,
      ...(options.intensityRange ? { intensityRange: options.intensityRange } : {}),
      maxScreenSpaceError: options.maxScreenSpaceError ?? (tiles ? 16 : 1.5),
      pointBudget: options.pointBudget ?? 3_000_000,
    };
  }

  /** Changes the style, the rest kept */
  setStyle(style: Partial<PointCloudStyle>): void {
    this.style = { ...this.style, ...style };
    // Kept for its creation in a new engine (the GPU lost and given back), none while it has no id
    if (this.id < 0) return;
    this.apply(this.map.engine, this.id);
    this.map.requestRender();
  }

  getStyle(): Readonly<PointCloudStyle> {
    return this.style;
  }

  /** @internal The files of a cloud cut in tiles now, the first opened first: those kept stay loaded */
  setFiles(urls: string[]): void {
    this.files = urls.map(absolute);
    if (this.id < 0) return;
    this.map.engine.setPointCloudFiles(this.id, this.files);
    this.map.requestRender();
  }

  /** Loading counters; undefined once removed, and while the map waits for a new engine (the GPU lost) */
  stats(): PointCloudStats | Tiles3dStats | undefined {
    if (this.id < 0) return undefined;

    return this.format === '3dtiles' ? this.map.engine.tiles3dStats(this.id) : this.map.engine.pointCloudStats(this.id);
  }

  /** What a COPC file says of itself (points, format, CRS, center, altitudes), once its head is read */
  info(): PointCloudInfo | undefined {
    return this.id < 0 || this.format === '3dtiles' ? undefined : this.map.engine.pointCloudInfo(this.id);
  }

  /** @internal The point picked (`pickFeature`, 'hoverfeature'): a Point at its longitude, latitude and height, its
   * attributes as properties */
  featureAt(index: number): Feature<PointCloudPoint> | undefined {
    if (this.id < 0 || this.format === '3dtiles') return undefined;

    const point = this.map.engine.pointCloudPoint(this.id, index);

    if (!point) return undefined;

    return {
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [...point.lonLat, point.height] },
      properties: point,
    };
  }

  private apply(engine: Engine, id: number): void {
    const s = this.style;

    if (this.format === '3dtiles') {
      engine.setTiles3dStyle(id, s.maxScreenSpaceError, 1, s.pointSize, new Float32Array());

      return;
    }

    const geoplateforme = /^https?:\/\/data\.geopf\.fr\//;
    const rate =
      this.options.requestsPerSecond ??
      (this.options.files || geoplateforme.test(this.url ?? '') ? GEOPLATEFORME_RATE : 0);

    engine.setPointCloudStyle(
      id,
      styleNumbers(s, rate),
      classPalette(s.classifications),
      rampTexels(s.elevationRamp).rgba,
    );
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id =
      this.format === '3dtiles'
        ? engine.addTiles3d(this.url ?? '', this.style.maxScreenSpaceError)
        : engine.addPointCloud(this.files, (wkt) => pointCloudCrs(wkt, this.options));

    this.apply(engine, id);

    return id;
  }
}

/** The files of a VPC, their URLs against `base` (the VPC's) */
const vpcItems = (vpc: VirtualPointCloud, base: string | undefined): PointCloudFile[] =>
  vpc.features.flatMap((item): PointCloudFile[] => {
    const asset = item.assets.data ?? Object.values(item.assets)[0];
    // West, south, east, north: the bottom and the top of a box of six left out
    const [west, south, east, north] = (item.bbox?.length === 6 ? [0, 1, 3, 4] : [0, 1, 2, 3]).map(
      (i) => item.bbox?.[i],
    );

    if (!asset || west === undefined || south === undefined || east === undefined || north === undefined) return [];

    return [
      { url: base === undefined ? asset.href : new URL(asset.href, base).href, bbox: [west, south, east, north] },
    ];
  });

/** The files of the VPC at a URL */
const readVpc = async (url: string): Promise<PointCloudFile[]> => vpcItems(await (await fetchOk(url)).json(), url);

/** Two boxes (west, south, east, north) overlap */
const overlaps = (a: PointCloudFile['bbox'], b: PointCloudFile['bbox']): boolean =>
  a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];

/**
 * The files of a Virtual Point Cloud over the view: `PointCloudOptions.files` (`url: '….vpc'` reads it so). From its
 * URL, read once (asked again after a failure), or itself
 */
export const vpcFiles = (vpc: string | VirtualPointCloud): PointCloudFiles => {
  const read: { files?: Promise<PointCloudFile[]> } = {};
  const all = (): Promise<PointCloudFile[]> => {
    if (read.files) return read.files;

    const files = typeof vpc === 'string' ? readVpc(absolute(vpc)) : Promise.resolve(vpcItems(vpc, undefined));

    read.files = files;
    files.catch(() => {
      delete read.files;
    });

    return files;
  };

  return async (bbox) => (await all()).filter((file) => overlaps(file.bbox, bbox));
};

/** The square of the distance of a file open, divided by this: twice as far, it still goes before a file not open */
const OPEN_BOOST = 4;

/** The square of the distance from `center` to the middle of a box, in degrees of latitude */
const distance2 = ([lon, lat]: LonLat, [west, south, east, north]: PointCloudFile['bbox']): number => {
  const dx = ((west + east) / 2 - lon) * Math.cos((lat * Math.PI) / 180);
  const dy = (south + north) / 2 - lat;

  return dx * dx + dy * dy;
};

/**
 * @internal The files of a cloud cut in tiles following the camera: asked over the view each time it stops (the
 * request before aborted), those nearest its center kept (`maxFiles`), none under `minZoom`; until the layer is removed
 */
export const followFiles = (
  map: {
    on(type: 'moveend', listener: () => void): () => void;
    getBounds: GeoMap['getBounds'];
    getCamera(): { center: LonLat; zoom: number };
  },
  layer: Pick<PointCloudLayer, 'setFiles' | 'whenRemoved'>,
  { files, minZoom = 14, maxFiles = 36 }: PointCloudOptions,
): void => {
  if (!files) return;

  const asking: { controller?: AbortController } = {};
  // The files open: they stay rather than give their place to others hardly nearer (closed, then opened and their
  // hierarchy fetched again, as the camera goes to and fro)
  const open = new Set<string>();
  const show = (urls: string[]) => {
    open.clear();
    urls.forEach((url) => {
      open.add(url);
    });
    layer.setFiles(urls);
  };
  const refresh = () => {
    asking.controller?.abort();

    const { center, zoom } = map.getCamera();

    if (zoom < minZoom) {
      show([]);

      return;
    }

    const controller = new AbortController();

    asking.controller = controller;
    files(map.getBounds(), { center, signal: controller.signal })
      .then((found) => {
        if (controller.signal.aborted) return;
        show(
          found
            .map((file) => ({ url: file.url, d: distance2(center, file.bbox) / (open.has(file.url) ? OPEN_BOOST : 1) }))
            .sort((a, b) => a.d - b.d)
            .slice(0, maxFiles)
            .map((file) => file.url),
        );
      })
      .catch(() => undefined);
  };
  const off = map.on('moveend', refresh);

  layer.whenRemoved.push(() => {
    off();
    asking.controller?.abort();
  });
  refresh();
};
