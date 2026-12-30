/**
 * The Isard viewer: a full-window map for local files (dropped, opened, or given to the local server) and for the
 * apps that drive it through its bridge (docs/guide/viewer.md). Query: `?bridge=1` (the local server's events),
 * `?basemap=` (a basemap name or `none`), `?data=` (a URL to add, repeatable; relative to the page), `?center=lon,lat`,
 * `?zoom=`.
 */

import {
  archiveDescription,
  type Basemap,
  type Feature,
  type FeatureFile,
  type FeatureFileFormat,
  GeoMap,
  PointCloudLayer,
} from 'isard';
import pkg from 'isard/package.json' with { type: 'json' };
import { reproject } from 'isard/projections';
import { NavigationControl } from 'isard/ui';
import { Bridge } from './bridge.ts';
import { type Entry, Layers, readFeatures } from './layers.ts';
import {
  type AddMessage,
  type Bounds,
  type GeoJsonCollection,
  type GeoJsonFeature,
  type HostMessage,
  isRecord,
  type LonLat,
  type ViewerMessage,
} from './protocol.ts';

const BASEMAPS = ['osm-positron', 'osm-liberty', 'osm-bright', 'ign-plan', 'ign-plan-grey', 'ign-ortho', 'none'];

const query = new URLSearchParams(location.search);
/** The element of an id, checked to be of a type */
const element = <T extends HTMLElement>(id: string, type: abstract new () => T): T => {
  const found = document.getElementById(id);

  if (!(found instanceof type)) throw new Error(`#${id}: no ${type.name} in the page`);

  return found;
};

const isLonLat = (values: number[]): values is LonLat => values.length === 2 && values.every(Number.isFinite);

const center = query.get('center')?.split(',').map(Number);
const zoom = Number(query.get('zoom'));
const map = await GeoMap.create(element('map', HTMLElement), {
  basemap: (query.get('basemap') ?? 'osm-positron') as Basemap,
  center: center && isLonLat(center) ? center : [2.35, 48.85],
  zoom: Number.isFinite(zoom) && query.has('zoom') ? zoom : 3,
  attributionControl: { compact: true },
}).catch((error: unknown) => {
  // No map (a browser without WebGPU): the host told why, before the bridge that drives a map exists (QGIS's panel
  // then opens the viewer in the web browser)
  new Bridge(() => undefined, { http: query.get('bridge') === '1' }).send({
    type: 'error',
    message: error instanceof Error ? error.message : String(error),
  });
  throw error;
});
map.addControl(new NavigationControl({ visualizePitch: true }), 'top-right');

// ── Messages ──

let bridge: Bridge | undefined;
const post = (message: ViewerMessage) => bridge?.send(message);
const toast = element('toast', HTMLDivElement);
let toastTimer = 0;
const report = (message: string, id?: string): void => {
  console.warn('isard viewer:', id ?? '', message);
  toast.textContent = id ? `${id}: ${message}` : message;
  toast.style.display = 'block';
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.style.display = 'none';
  }, 5000);
  post({ type: 'error', message, ...(id ? { id } : {}) });
};

const layers = new Layers(map, report);

const fit = (bounds: Bounds, padding = 40, duration = 0): void => {
  // A point, a small box: no closer than a street
  map.fitBounds(bounds, { padding, duration, pitch: 0, bearing: 0, maxZoom: 18 });
};

/** The host fitted the view itself (a camera, bounds): a file read later does not move it */
let hostFitted = false;

/** Asks a layer's entry again until `done` finds in it what it waits for, for 30 s at most: its data is still read */
const askUntil = (id: string, done: (entry: Entry) => boolean): void => {
  const start = Date.now();
  const poll = () => {
    const entry = layers.entries.get(id);

    if (entry && !done(entry) && !entry.error && Date.now() - start < 30_000) setTimeout(poll, 300);
  };

  poll();
};

/** Fits the view to a file's layer once it is read, unless the host fitted it */
const fitWhenRead = (id: string): void =>
  askUntil(id, ({ bounds }) => {
    if (bounds && !hostFitted) fit(bounds);

    return bounds !== undefined;
  });

/** Applies a host message */
const apply = (message: HostMessage): void => {
  try {
    switch (message.type) {
      case 'camera': {
        hostFitted = true;

        const camera = {
          center: message.center,
          zoom: message.zoom,
          ...(message.pitch === undefined ? {} : { pitch: message.pitch }),
          ...(message.bearing === undefined ? {} : { bearing: message.bearing }),
        };

        if (message.duration) map.easeTo(camera, message.duration);
        else map.setCamera(camera);
        break;
      }
      case 'fitBounds':
        hostFitted = true;
        fit(message.bounds, message.padding ?? 40, message.duration ?? 0);
        break;
      case 'basemap':
        map.setBasemap(message.name as Basemap);
        basemapSelect.value = message.name;
        break;
      case 'terrain':
        map.setTerrain(message.value);
        break;
      case 'remove':
        layers.remove(message.id);
        break;
      case 'clear':
        layers.clear();
        break;
      case 'select':
        layers.select(message.id, message.index);
        break;
      default:
        if (typeof message.type === 'string' && message.type.startsWith('add') && 'id' in message) {
          if (typeof message.id !== 'string' || !message.id) throw new Error(`${message.type} without an id`);
          layers.add(message);
          if (message.type === 'addFile') fitWhenRead(message.id);
        }
      // Other types are ignored: later versions of the protocol
    }
  } catch (error) {
    report(error instanceof Error ? error.message : String(error), 'id' in message ? String(message.id) : undefined);
  }
};

bridge = new Bridge(apply, { http: query.get('bridge') === '1' });

// The view, once it stops (a little after: an animation's last moves come together)
let moveTimer = 0;
map.on('moveend', () => {
  clearTimeout(moveTimer);
  moveTimer = window.setTimeout(() => {
    const { center: c, zoom: z, pitch, bearing } = map.getCamera();

    post({
      type: 'moveend',
      camera: { center: [c[0], c[1]], zoom: z, pitch, bearing },
      bounds: map.getBounds(),
    });
  }, 150);
});

map.on('click', async ({ point, lonLat }) => {
  const picked = await map.pickFeature(point, { radius: 4 });
  const entry = picked && layers.find(picked.layer);
  const hitOf = (): Extract<ViewerMessage, { type: 'click' }>['hit'] => {
    if (!picked || !entry) return null;

    const m = entry.message;
    const properties =
      m.type === 'addGeoJSON'
        ? (m.data.features[picked.index]?.properties ?? null)
        : (picked.feature?.properties ?? null);

    return { id: entry.id, index: picked.index, properties };
  };
  const hit = hitOf();

  post({ type: 'click', lonLat: lonLat ? [lonLat[0], lonLat[1]] : null, hit });
});

// ── Files ──

/** The ids given to files still being read */
const given = new Set<string>();

/** A layer id from a file name, unique */
const idOf = (name: string): string => {
  let id = name;

  for (let n = 2; given.has(id) || layers.entries.has(id); n += 1) id = `${name}-${n}`;
  given.add(id);

  return id;
};

type Geometry = NonNullable<GeoJsonFeature['geometry']>;

const isGeometry = (value: unknown): value is Geometry =>
  isRecord(value) &&
  typeof value.type === 'string' &&
  (value.geometries === undefined || Array.isArray(value.geometries));
/** A feature: its geometry null (or left out), or a geometry */
const isFeature = (value: unknown): value is GeoJsonFeature =>
  isRecord(value) &&
  value.type === 'Feature' &&
  (value.geometry === undefined || value.geometry === null || isGeometry(value.geometry));
/** A collection, kept whole (a `crs` member reprojects it) */
const isCollection = (value: Record<string, unknown>): value is Record<string, unknown> & GeoJsonCollection =>
  value.type === 'FeatureCollection' && Array.isArray(value.features) && value.features.every(isFeature);

/** A feature collection from parsed JSON: a collection, a feature, a geometry, or TopoJSON (read by a layer from its
 * text) */
const collection = async (json: unknown, text: string): Promise<GeoJsonCollection> => {
  if (!isRecord(json)) throw new Error('not GeoJSON');
  if (json.type === 'Topology') {
    if (!isRecord(json.objects) || !Array.isArray(json.arcs)) throw new Error('not TopoJSON');

    // Each of its objects, one after the other
    const read = await Promise.all(
      Object.keys(json.objects).map((name) =>
        readFeatures(map, { bytes: new TextEncoder().encode(text), format: 'topojson', name }),
      ),
    );

    return { type: 'FeatureCollection', features: read.flatMap(({ features }) => features) };
  }
  if (json.type === 'FeatureCollection') {
    if (!isCollection(json)) throw new Error('not GeoJSON: its features');

    return json;
  }
  if (json.type === 'Feature') {
    if (!isFeature(json)) throw new Error('not GeoJSON: a feature');

    // Its own `crs` member applied here: the collection has none
    return reproject(json as unknown as Feature) as unknown as GeoJsonCollection;
  }
  if (!isGeometry(json)) throw new Error('not GeoJSON');

  return { type: 'FeatureCollection', features: [{ type: 'Feature', geometry: json, properties: {} }] };
};

const kindOf = (name: string) => {
  const lower = name.toLowerCase().replace(/[?#].*$/, '');

  if (lower.endsWith('.laz') || lower.endsWith('.las')) return 'pointcloud';
  if (lower.endsWith('.pmtiles')) return 'pmtiles';
  if (lower.endsWith('.glb') || lower.endsWith('.gltf')) return 'model';
  if (lower.endsWith('.kml')) return 'kml';
  if (lower.endsWith('.gpx')) return 'gpx';
  if (lower.endsWith('.csv')) return 'csv';
  if (lower.endsWith('.zip') || lower.endsWith('.shp')) return 'shapefile';
  if (lower.endsWith('.mbtiles')) return 'mbtiles';
  if (lower.endsWith('tileset.json')) return 'tiles3d';

  return 'json';
};

/** Adds a file (dropped or opened: read in the page) or a URL; `at`: where a model goes */
const addSource = async (name: string, source: File | string, at?: LonLat): Promise<void> => {
  const id = idOf(name.replace(/^.*\//, '').replace(/[?#].*$/, ''));
  const kind = kindOf(name);
  const text = async () => (typeof source === 'string' ? (await fetchOk(source)).text() : source.text());
  const url = () => (typeof source === 'string' ? source : URL.createObjectURL(source));
  // The file as a layer reads it: by its URL, or from the bytes of a dropped file (a Shapefile's: its zip, or its `.shp`)
  const fileOf = async (format: FeatureFileFormat): Promise<FeatureFile> =>
    typeof source === 'string'
      ? { url: source, format }
      : { bytes: new Uint8Array(await source.arrayBuffer()), format };

  try {
    switch (kind) {
      case 'json': {
        const body = await text();
        const data = await collection(JSON.parse(body), body);
        const entry = layers.add({ type: 'addGeoJSON', id, name, data });

        if (entry.bounds) fit(entry.bounds);
        break;
      }
      case 'kml':
      case 'gpx':
      case 'csv':
      case 'shapefile': {
        const data = await readFeatures(map, await fileOf(kind));
        const entry = layers.add({ type: 'addGeoJSON', id, name, data });

        if (entry.bounds) fit(entry.bounds);
        break;
      }
      case 'pmtiles': {
        const u = url();
        const { bounds } = await archiveDescription(`pmtiles://${u}`).catch((error: unknown) => {
          if (typeof source !== 'string') URL.revokeObjectURL(u);
          throw error;
        });

        layers.add({ type: 'addPmtiles', id, name, url: u }, typeof source === 'string' ? {} : { blob: u });
        if (bounds) fit(bounds);
        break;
      }
      case 'pointcloud': {
        const u = url();

        layers.add({ type: 'addPointCloud', id, name, url: u }, typeof source === 'string' ? {} : { blob: u });
        flyToCloud(id);
        break;
      }
      case 'model': {
        const u = url();
        const lonLat = at ?? map.getCamera().center;

        layers.add(
          { type: 'addModels', id, name, url: u, instances: [{ lonLat }] },
          typeof source === 'string' ? {} : { blob: u },
        );
        break;
      }
      case 'tiles3d': {
        const u = url();

        layers.add({ type: 'addTiles3d', id, name, url: u }, typeof source === 'string' ? {} : { blob: u });
        break;
      }
      case 'mbtiles':
        throw new Error('MBTiles are read by the local server: bun scripts/dev/viewer.ts file.mbtiles');
    }
  } catch (error) {
    report(error instanceof Error ? error.message : String(error), id);
  } finally {
    // Read or refused: a layer added holds its id itself, another file may take it otherwise
    given.delete(id);
  }
};

const fetchOk = async (url: string): Promise<Response> => {
  const response = await fetch(url);

  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);

  return response;
};

/** Goes to a point cloud once its head is read */
const flyToCloud = (id: string): void =>
  askUntil(id, (entry) => {
    const cloud = entry.handles[0];
    const info = cloud instanceof PointCloudLayer ? cloud.info() : undefined;

    if (!info) return false;
    map.easeTo({ center: info.center, zoom: 16, pitch: 50 }, 800);

    const [lon, lat] = info.center;

    // Some 500 m round its center: what is read first gives no extent
    entry.bounds = [lon - 0.005, lat - 0.005, lon + 0.005, lat + 0.005];

    return true;
  });

/** A Shapefile's parts dropped together (`.shp`, `.dbf`, `.prj`, `.cpg`): read as one layer */
const addShapefileParts = async (shp: File, parts: File[]): Promise<void> => {
  const id = idOf(shp.name);
  const part = (extension: string) =>
    parts.find((f) => f.name.toLowerCase() === shp.name.toLowerCase().replace(/\.shp$/, `.${extension}`));
  const [dbf, prj, cpg] = ['dbf', 'prj', 'cpg'].map(part);

  try {
    const data = await readFeatures(map, {
      parts: {
        shp: new Uint8Array(await shp.arrayBuffer()),
        ...(dbf ? { dbf: new Uint8Array(await dbf.arrayBuffer()) } : {}),
        ...(prj ? { prj: await prj.text() } : {}),
        ...(cpg ? { cpg: await cpg.text() } : {}),
      },
      format: 'shapefile',
    });
    const entry = layers.add({ type: 'addGeoJSON', id, name: shp.name, data });

    if (entry.bounds) fit(entry.bounds);
  } catch (error) {
    report(error instanceof Error ? error.message : String(error), id);
  } finally {
    // Read or refused: a layer added holds its id itself, another file may take it otherwise
    given.delete(id);
  }
};

/** The parts of a Shapefile beside its .shp, not layers of their own */
const SHAPEFILE_PART = /\.(?:dbf|prj|cpg|cst|shx|sbn|sbx|qmd|xml)$/i;

const addFiles = (files: Iterable<File>, at?: LonLat) => {
  const all = Array.from(files);

  all.forEach((file) => {
    if (/\.shp$/i.test(file.name)) void addShapefileParts(file, all);
    else if (!SHAPEFILE_PART.test(file.name)) void addSource(file.name, file, at);
  });
};

let depth = 0;
window.addEventListener('dragenter', (event) => {
  if (!event.dataTransfer?.types.includes('Files')) return;
  depth += 1;
  document.body.classList.add('dragging');
});
window.addEventListener('dragleave', () => {
  depth = Math.max(0, depth - 1);
  if (depth === 0) document.body.classList.remove('dragging');
});
window.addEventListener('dragover', (event) => event.preventDefault());
window.addEventListener('drop', (event) => {
  event.preventDefault();
  depth = 0;
  document.body.classList.remove('dragging');

  const rect = map.getCanvas().getBoundingClientRect();
  const at = map.unproject([event.clientX - rect.left, event.clientY - rect.top]);

  addFiles(event.dataTransfer?.files ?? [], at ? [at[0], at[1]] : undefined);
});
const open = element('open', HTMLInputElement);
open.addEventListener('change', () => {
  addFiles(open.files ?? []);
  open.value = '';
});

// ── Panel ──

const panel = element('panel', HTMLElement);
const collapse = element('collapse', HTMLButtonElement);
collapse.addEventListener('click', () => {
  const collapsed = panel.classList.toggle('collapsed');

  collapse.textContent = collapsed ? '+' : '–';
  collapse.setAttribute('aria-expanded', String(!collapsed));
  collapse.setAttribute('aria-label', collapsed ? 'Expand the panel' : 'Collapse the panel');
});

const basemapSelect = element('basemap', HTMLSelectElement);
const initial = query.get('basemap') ?? 'osm-positron';
(BASEMAPS.includes(initial) ? BASEMAPS : [...BASEMAPS, initial]).forEach((name) => {
  basemapSelect.append(new Option(name, name, name === initial, name === initial));
});
basemapSelect.addEventListener('change', () => apply({ type: 'basemap', name: basemapSelect.value }));

const KINDS: Record<AddMessage['type'], string> = {
  addGeoJSON: 'features',
  addFile: 'features',
  addRaster: 'raster',
  addPmtiles: 'PMTiles',
  addVectorTiles: 'vector tiles',
  addPointCloud: 'points',
  addTiles3d: '3D Tiles',
  addModels: 'model',
};

const list = element('layers', HTMLUListElement);
const empty = element('empty', HTMLParagraphElement);
layers.onChange = () => {
  list.replaceChildren(
    ...[...layers.entries.values()].reverse().map((entry) => {
      const li = document.createElement('li');

      if (entry.error) li.className = 'error';

      const check = document.createElement('input');

      check.type = 'checkbox';
      check.checked = entry.visible;
      check.setAttribute('aria-label', `Show ${entry.id}`);
      check.addEventListener('change', () => layers.setVisible(entry.id, check.checked));

      const name = document.createElement('span');

      name.className = 'name';
      name.textContent = entry.message.name ?? entry.id;
      name.title = entry.error ?? 'Zoom to the layer';
      name.addEventListener('click', () => {
        if (entry.bounds) fit(entry.bounds, 40, 600);
      });

      const kind = document.createElement('span');

      kind.className = 'kind';
      kind.textContent = KINDS[entry.message.type];

      const remove = document.createElement('button');

      remove.type = 'button';
      remove.className = 'icon';
      remove.textContent = '×';
      remove.setAttribute('aria-label', `Remove ${entry.id}`);
      remove.addEventListener('click', () => layers.remove(entry.id));
      li.append(check, name, kind, remove);

      return li;
    }),
  );
  empty.style.display = layers.entries.size ? 'none' : '';
};

// URLs of the query (relative to the page)
query.getAll('data').forEach((url) => {
  void addSource(url, url);
});

post({ type: 'ready', version: pkg.version });
