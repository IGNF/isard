/**
 * Panoramax (https://panoramax.fr), the open street-level photos of the IGN and OpenStreetMap France: its sequences
 * and photos as vector tiles with their MapLibre style (`map.vectorTiles({ style: panoramaxStyle() })`), a photo's
 * data from its STAC API (`panoramaxPicture`) and the photo standing where it was taken (`panoramaxPhoto` for
 * `map.addPhoto`). Its API answers any page (CORS), no key.
 */

import { withHeaders } from './engine/requests.ts';
import type { PanoramaPhoto } from './layers/panoramas.ts';
import type { PhotoOptions } from './layers/photos.ts';
import type { LonLat } from './types.ts';
import { isRecord } from './util/guards.ts';

/** The IGN's Panoramax instance */
export const PANORAMAX_API = 'https://panoramax.ign.fr/api';

/** Panoramax's style of an instance: its sequences (lines), its photos (circles, from zoom 15: their `id`, `heading`,
 * `type`: `flat` or `equirectangular`, `ts`) and their density far away */
export const panoramaxStyle = (api = PANORAMAX_API): string => `${api}/map/style.json`;

/** A Panoramax photo: where and when it was taken, the way it looked, its images, who took it and its licence */
export interface PanoramaxPicture {
  id: string;
  /** Its sequence */
  sequence: string;
  lonLat: LonLat;
  /** When it was taken (ISO 8601, its time zone's) */
  date: string;
  /** Degrees clockwise from the north of its middle */
  heading: number;
  /** A flat photo, or a 360° one (equirectangular) */
  projection: 'flat' | 'equirectangular';
  /** Its field of view across, degrees (360 for a 360° photo) */
  fov: number;
  /** Its width over its height (its camera's sensor; 4 / 3 when unknown) */
  aspect: number;
  /** Its images: 2048 pixels across (`sd`), the original (`hd`), 500 pixels (`thumbnail`) */
  images: { sd: string; hd: string; thumbnail: string };
  /** Who took it (an account or an organization) */
  producer: string;
  /** Its licence's id (`etalab-2.0`, `CC-BY-SA-4.0`…) */
  license: string;
  /** The photos before and after it in its sequence */
  previous?: string;
  next?: string;
}

/** A value of a record as a string, '' without */
const text = (value: unknown): string => (typeof value === 'string' ? value : '');

/** The URL of a STAC link (`next`, `prev`…) */
const linkOf = (links: unknown, rel: string): string | undefined => {
  const link = Array.isArray(links) ? links.find((l) => isRecord(l) && l.rel === rel) : undefined;

  return isRecord(link) ? text(link.href) || undefined : undefined;
};

/** The id of a photo a STAC link points to (`…/items/<id>`) */
const linkedId = (links: unknown, rel: string): string | undefined =>
  linkOf(links, rel)?.split('/').at(-1) || undefined;

/** A photo from its STAC item (`/search?ids=…`) */
export const pictureOf = (item: unknown): PanoramaxPicture | undefined => {
  if (!isRecord(item) || !isRecord(item.properties) || !isRecord(item.geometry) || !isRecord(item.assets)) {
    return undefined;
  }

  const { properties: p, geometry, assets } = item;
  const [lon, lat] = Array.isArray(geometry.coordinates) ? geometry.coordinates : [];
  const camera = isRecord(p['pers:interior_orientation']) ? p['pers:interior_orientation'] : {};
  const fov = typeof camera.field_of_view === 'number' ? camera.field_of_view : 70;
  const [width, height] = Array.isArray(camera.sensor_array_dimensions) ? camera.sensor_array_dimensions : [];
  const href = (name: string) => (isRecord(assets[name]) ? text(assets[name].href) : '');

  const [previous, next] = [linkedId(item.links, 'prev'), linkedId(item.links, 'next')];

  if (typeof lon !== 'number' || typeof lat !== 'number') return undefined;

  return {
    id: text(item.id),
    sequence: text(item.collection),
    lonLat: [lon, lat],
    date: text(p.datetimetz) || text(p.datetime),
    heading: typeof p['view:azimuth'] === 'number' ? p['view:azimuth'] : 0,
    projection: fov >= 360 ? 'equirectangular' : 'flat',
    fov,
    aspect: typeof width === 'number' && typeof height === 'number' && height > 0 ? width / height : 4 / 3,
    images: { sd: href('sd'), hd: href('hd'), thumbnail: href('thumb') },
    producer: text(p['geovisio:producer']),
    license: text(p.license),
    ...(previous && { previous }),
    ...(next && { next }),
  };
};

/** A Panoramax photo by its id (a picture's `id` in its tiles), from the instance's STAC API */
export const panoramaxPicture = async (id: string, api = PANORAMAX_API): Promise<PanoramaxPicture> => {
  const url = `${api}/search?ids=${encodeURIComponent(id)}`;
  const response = await fetch(url, withHeaders(url));

  if (!response.ok) throw new Error(`isard: ${url}: ${response.status}`);

  const body: unknown = await response.json();
  const picture = isRecord(body) && Array.isArray(body.features) ? pictureOf(body.features[0]) : undefined;

  if (!picture) throw new Error(`isard: no Panoramax photo ${id}`);

  return picture;
};

/** A Panoramax photo as `map.addPhoto` takes it: its image of 2048 pixels across, where it was taken, facing its way */
export const panoramaxPhoto = (picture: PanoramaxPicture): PhotoOptions => ({
  url: picture.images.sd,
  lonLat: picture.lonLat,
  heading: picture.heading,
  projection: picture.projection,
  fov: picture.fov,
});

/** Where `panoramaxSequence` reads a sequence */
export interface PanoramaxSequenceOptions {
  /** The instance's STAC API (default the IGN's) */
  api?: string;
  /** Photos at most (default 2000) */
  max?: number;
  /** A photo's id: the photos around it, half before and half after (a long sequence: a survey car's day), instead of
   * the sequence's first */
  around?: string;
}

/** A page of a sequence's STAC items: its photos, the pages before and after it */
const sequencePage = async (url: string) => {
  const response = await fetch(url, withHeaders(url));

  if (!response.ok) throw new Error(`isard: ${url}: ${response.status}`);

  const body: unknown = await response.json();
  const items: unknown[] = isRecord(body) && Array.isArray(body.features) ? body.features : [];

  return {
    pictures: items.flatMap((item) => pictureOf(item) ?? []),
    prev: isRecord(body) ? linkOf(body.links, 'prev') : undefined,
    next: isRecord(body) ? linkOf(body.links, 'next') : undefined,
  };
};

/**
 * The photos of a sequence in their order (its STAC items, page after page), `max` at most: from its first, or
 * `around` a photo (the page holding it, then those before and after). `options` may be the API's URL alone
 */
export const panoramaxSequence = async (
  sequence: string,
  options: string | PanoramaxSequenceOptions = {},
  maxPictures?: number,
): Promise<PanoramaxPicture[]> => {
  const {
    api = PANORAMAX_API,
    max = maxPictures ?? 2000,
    around,
  } = typeof options === 'string' ? { api: options } : options;
  const items = `${api}/collections/${encodeURIComponent(sequence)}/items?limit=500`;
  const first = await sequencePage(around ? `${items}&withPicture=${encodeURIComponent(around)}` : items);
  const pictures = first.pictures;
  /** Where the photo asked for is (-1 without): as many before it, and after it, as half `max` */
  const at = () => pictures.findIndex((p) => p.id === around);
  let [prev, next] = [around ? first.prev : undefined, first.next];

  while (prev && at() >= 0 && at() < Math.floor(max / 2)) {
    const page = await sequencePage(prev);

    pictures.unshift(...page.pictures);
    prev = page.prev;
  }
  while (next && pictures.length - at() - 1 < (around ? Math.ceil(max / 2) : max)) {
    const page = await sequencePage(next);

    pictures.push(...page.pictures);
    next = page.next;
  }

  const start = Math.max(0, Math.min(at() - Math.floor(max / 2), pictures.length - max));

  return pictures.slice(start, start + max);
};

/** The 360° photos of a sequence as `map.addPanoramas({ photos })` takes them: their images of 2048 pixels across,
 * where they were taken, their middles facing their headings */
export const panoramaxPanoramas = (pictures: readonly PanoramaxPicture[]): PanoramaPhoto[] =>
  pictures
    .filter((p) => p.projection === 'equirectangular')
    .map((p) => ({ id: p.id, url: p.images.sd, lonLat: p.lonLat, heading: p.heading }));
