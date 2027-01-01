/**
 * The hand-written part of the street-level panoramas (`generated/imagery/panoramas.ts`, declared in Rust): their files
 * read once added, the panorama shown and its images downloaded, the walk's clicks, keys and wheel listened to on the
 * map. The engine holds the set as one layer (`addPanoramas`), the panorama shown in it (`setPanorama`,
 * `setPanoramaImage`); the walk's choices (the nearest, the next ahead, the eye's height) are `isard-layers::imagery`
 * through the imagery module. Either the oriented images of a vehicle's cameras around each of its positions
 * (Stereopolis, the iTowns immersive examples: their positions and attitudes as GeoJSON points, Lambert-93 by default,
 * altitudes NGF-IGN69 raised by the RAF20 geoid onto the IGN relief; the calibration of the cameras as JSON; the images
 * from a URL template with `{cameraId}` and `{panoId}`), or 360° photos (`photos`: one equirectangular image each,
 * where it was taken and the way its middle faces: Panoramax's).
 *
 * ```ts
 * const panoramas = map.addPanoramas({ url, orientationsUrl, calibrationUrl });
 * await panoramas.ready;
 * await panoramas.show(panoramas.nearest([2.3345, 48.8505])?.index ?? 0);
 * ```
 */
import { geoidByDefault, gridNorth, inverseMany } from '../generated/geodesy/geodesy.ts';
import {
  type PanoramaPhoto,
  panoramaAhead,
  panoramaEyeHeight,
  panoramaNearest,
  panoramaPhotoCamera,
  panoramasToTrueNorth,
  readPanoramaCalibrations,
  readPanoramaOrientations,
} from '../generated/imagery/module.ts';
import type { PanoramaOptions } from '../generated/imagery/panoramas.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import type { LonLat } from '../types.ts';
import { fetchOk } from '../util/fetch.ts';
import { errorWithoutSecrets } from '../util/secrets.ts';

/** A panorama: where it is and which way the vehicle faced */
export interface Panorama {
  index: number;
  id: number | string;
  lonLat: LonLat;
  /** Metres above the ellipsoid; a photo's follows the ground under it as the relief loads */
  height: number;
  /** Degrees clockwise from north */
  heading: number;
}

/** A frame that is east, north, up */
const identity = [1, 0, 0, 0, 1, 0, 0, 0, 1];

/** The longest wait for the relief under a panorama's eye to load (`followRelief`): IGN's relief tiles at the view's
 * center arrive within a second or two */
const RELIEF_WAIT_MS = 5000;

/** What shows a panorama of a set (its index): its frame to east, north, up (row-major), its cameras (a JSON array of
 * `CameraCalibration`s, as the engine takes them), their images' URLs */
interface PanoramaSource {
  rotation(index: number): readonly number[];
  cameras(index: number): string;
  images(index: number): string[];
  /** Where a photo stands now, metres above the ellipsoid: its height counts from the ground, known once the relief
   * there is loaded (undefined until) */
  height?(index: number): number | undefined;
}

/** The panoramas of a set, one shown at a time: their files read, the walk */
export abstract class PanoramasBase extends Layer {
  /** The panorama shown, if any */
  current: Panorama | undefined;
  /** The panoramas, in their order: 360° photos' at once, a vehicle's once its files are read (`ready`) */
  list: readonly Panorama[] = [];

  /** The map: its street-level eye, its ground, its clicks, keys and wheel */
  readonly #map: GeoMap;
  /** The panoramas' files read: their list and what shows each */
  readonly #read: Promise<void>;
  #source: PanoramaSource | undefined;
  /** The panoramas' positions, longitude and latitude each, as the walk's functions take them */
  #positions = new Float64Array();
  readonly #backgroundDistance: number;
  /** Counts the panoramas shown: an image arriving for one shown before is not given */
  #shown = 0;
  /** The downloads of the panorama shown, aborted by the next one shown, by `hide` or by the removal */
  #loading: AbortController | undefined;
  /** The image files received of the panorama shown, by camera: what gives its images again without downloading them */
  #files = new Map<number, Blob>();
  /** Stops the walk (`enter`) */
  #stopWalking: (() => void) | undefined;
  /** A step of the wheel under way */
  #moving = false;

  /** @internal */
  constructor(map: GeoMap, options: PanoramaOptions) {
    super(map);
    this.#map = map;
    this.#backgroundDistance = options.backgroundDistance ?? 1000;

    let failedUrl: string | undefined;
    const failed = (url: string) => {
      failedUrl ??= url;
    };

    // 360° photos at once, a vehicle's once its files are read
    this.#read = options.photos
      ? Promise.resolve(this.#take(photoPanoramas(map, options.photos)))
      : map.track(calibratedPanoramas(map, options, failed)).then((read) => this.#take(read));
    // Told once here; `ready` rejects with it for whoever waits
    this.#read.catch((error: unknown) =>
      map.failed(error, { layer: this, url: failedUrl }, (e) => console.warn('isard: panoramas', e)),
    );
    this.whenRemoved.push(() => {
      this.#shown++;
      this.#loading?.abort();
      this.#files.clear();
      this.current = undefined;
      if (this.#stopWalking) this.#leaveStreet();
    });
  }

  /** The panoramas read, and what shows each */
  #take({ list, source }: { list: Panorama[]; source: PanoramaSource }): void {
    this.list = list;
    this.#source = source;
    this.#positions = Float64Array.from(list.flatMap((p) => p.lonLat));
  }

  /** Resolves once their files are read and the map has drawn what it shows; rejects if a file could not be read */
  override get ready(): Promise<void> {
    return this.#read.then(() => super.ready);
  }

  /** @internal Given to an engine (again to a new one): the panorama shown shown again, its images not downloaded
   * again */
  override attach(engine: Engine): void {
    super.attach(engine);
    const { current } = this;
    const source = this.#source;

    if (!current) return;
    if (source && this.#files.size > 0) this.#placeAgain(current, source).catch(report);
    else this.show(current.index).catch(report);
  }

  /** The panorama nearest to a position (none before they are read) */
  nearest(lonLat: LonLat): Panorama | undefined {
    return this.list[panoramaNearest(this.#positions, lonLat)];
  }

  /** Shows a panorama (its index in `list`), once they are read: projected as soon as its first image arrives, the
   * others after */
  async show(index: number): Promise<void> {
    await this.#read;

    const pano = this.list[index];
    const source = this.#source;

    if (!pano || !source || this.removed) return;

    const shown = ++this.#shown;
    // The images of the panorama shown before: no longer downloaded nor decoded
    const controller = new AbortController();

    this.#loading?.abort();
    this.#loading = controller;
    this.current = pano;
    this.#files = new Map();
    this.#stand(pano);
    this.#followRelief(pano).catch(report);
    this.#place(pano, source);

    const images = Promise.all(
      source.images(index).map(async (src, k) => {
        const response = await fetchOk(src, { signal: controller.signal });

        const blob = await response.blob();

        if (controller.signal.aborted) return;

        this.#files.set(k, blob);
        this.#give(shown, k, await decoded(blob));
      }),
    );

    // Another panorama shown, or this one hidden, meanwhile: not a failure
    await images.catch((error: unknown) => {
      if (!controller.signal.aborted) throw error;
    });
  }

  /** Tells the engine where a panorama stands and what shows it; the images it had of the one before are let go */
  #place(pano: Panorama, source: PanoramaSource): void {
    if (this.id >= 0) {
      this.map.engine.setPanorama(
        this.id,
        pano.lonLat[0],
        pano.lonLat[1],
        pano.height,
        Float64Array.from(source.rotation(pano.index)),
        source.cameras(pano.index),
        this.#backgroundDistance,
      );
    }
    this.map.requestRender();
  }

  /** Gives the engine the image of camera `k` for the panorama shown as number `shown` */
  #give(shown: number, k: number, image: ImageBitmap): void {
    // Another panorama shown since: this image is not its. The engine takes it (closes it once copied)
    if (shown === this.#shown && this.id >= 0) {
      this.map.engine.setPanoramaImage(this.id, k, image);
      this.map.requestRender();
    } else image.close();
  }

  /** Puts the panorama shown where it stands now, its downloads going on. The engine lets go of its images with its
   * former place: those received are decoded again before, and given with the new place, no frame drawn without them */
  async #placeAgain(pano: Panorama, source: PanoramaSource): Promise<void> {
    const shown = this.#shown;
    const files = [...this.#files];

    if (files.length === 0) {
      this.#place(pano, source);

      return;
    }

    const images = await Promise.all(files.map(async ([k, file]) => [k, await decoded(file)] as const));

    if (shown === this.#shown) this.#place(pano, source);
    images.forEach(([k, image]) => {
      this.#give(shown, k, image);
    });
  }

  /** Hides the panorama shown */
  hide(): void {
    this.#shown++;
    this.#loading?.abort();
    this.#files.clear();
    this.current = undefined;
    if (this.id >= 0) this.map.engine.clearPanorama(this.id);
    this.map.requestRender();
  }

  /**
   * Street-level walk from panorama to panorama (the iTowns immersive view): the eye on a panorama, the drag
   * turning it; a click goes to the panorama nearest to the clicked point, the wheel to the nearest one ahead (or
   * behind), Z and S (or Page Up and Page Down) to the next and the previous ones. Starts on the panorama `index`,
   * else the one nearest to `near`
   */
  async enter(start: { index?: number; near?: LonLat } = {}): Promise<void> {
    await this.#read;
    // Removed while its files were read: nothing to walk in
    if (this.removed) return;

    const first = start.index ?? (start.near && this.nearest(start.near)?.index) ?? 0;

    this.#stopWalking?.();
    this.#stopWalking = this.#listen();
    await this.go(first, this.list[first]?.heading);
  }

  /** Follows the clicks on the map, the keys typed on it and its wheel (taken from the map's own: its zoom, the eye's
   * field of view); returns what stops */
  #listen(): () => void {
    const off = this.#map.on('click', ({ lonLat }) => {
      const target = lonLat && this.nearest(lonLat);

      if (target && target !== this.current) this.go(target.index).catch(report);
    });
    const onKey = (e: KeyboardEvent) => {
      const step = { z: 1, Z: 1, PageUp: 1, s: -1, S: -1, PageDown: -1 }[e.key];

      // Ctrl+S, Ctrl+Z… are the browser's
      if (!step || !this.current || e.ctrlKey || e.metaKey || e.altKey) return;
      e.preventDefault();
      this.go((this.current.index + step + this.list.length) % this.list.length).catch(report);
    };
    const onWheel = (e: WheelEvent) => {
      // Before the map's own wheel
      e.preventDefault();
      e.stopImmediatePropagation();
      // One step per notch, the next ones once it is shown
      if (this.#moving || e.deltaY === 0) return;

      const target = this.ahead(e.deltaY < 0);

      if (!target) return;
      this.#moving = true;
      this.go(target.index)
        .catch(report)
        .finally(() => {
          this.#moving = false;
        });
    };
    const container = this.#map.getContainer();

    container.addEventListener('keydown', onKey);
    container.addEventListener('wheel', onWheel, { capture: true, passive: false });

    return () => {
      off();
      container.removeEventListener('keydown', onKey);
      container.removeEventListener('wheel', onWheel, { capture: true });
    };
  }

  /** The nearest panorama ahead of the eye (within 60° of where it looks), or behind it */
  ahead(forward = true): Panorama | undefined {
    const eye = this.#map.getFirstPerson();
    const here = this.current;

    if (!eye || !here) return undefined;

    return this.list[panoramaAhead(this.#positions, here.index, eye.bearing, forward)];
  }

  /** Goes to a panorama during the walk, the eye looking the same way (or `bearing`) */
  async go(index: number, bearing?: number): Promise<void> {
    await this.#read;

    const pano = this.list[index];

    if (!pano || this.removed) return;
    this.#stand(pano);

    const eye = this.#map.getFirstPerson();

    this.#map.setFirstPerson({
      lonLat: pano.lonLat,
      // The eye at the panorama's cameras, above the ground there
      height: panoramaEyeHeight(pano.height, this.#map.elevationAt(pano.lonLat)),
      bearing: bearing ?? eye?.bearing ?? pano.heading,
      ...(eye ? { pitch: eye.pitch, fov: eye.fov } : {}),
    });
    await this.show(index);
  }

  /** Puts a photo at its height above the ground as the map has it now */
  #stand(pano: Panorama): void {
    pano.height = this.#source?.height?.(pano.index) ?? pano.height;
  }

  /**
   * Keeps the eye at the panorama's cameras while the relief under it refines: the eye's height counts from the ground
   * the map has loaded, of which a walk entered right after the map was made, or a street first seen from afar, gets
   * the finer tiles only later. Once the map has loaded what it shows (`RELIEF_WAIT_MS` at most: a map drawing a video
   * never goes idle), the height is set again from the ground then, if the eye is still on that panorama; a photo, whose
   * own height counts from the ground, is placed again where it stands, its image kept.
   */
  async #followRelief(pano: Panorama): Promise<void> {
    // The GPU lost for good is reported by the map
    const idle = this.#map.whenIdle().catch(() => undefined);

    await Promise.race([idle, new Promise((resolve) => setTimeout(resolve, RELIEF_WAIT_MS))]);
    if (this.removed) return;

    const before = pano.height;

    this.#stand(pano);

    const eye = this.#map.getFirstPerson();
    const height = panoramaEyeHeight(pano.height, this.#map.elevationAt(pano.lonLat));
    // The eye's place comes back through the map's projection: equal to about a millimetre
    const there = eye && Math.hypot(eye.lonLat[0] - pano.lonLat[0], eye.lonLat[1] - pano.lonLat[1]) < 1e-8;

    if (eye && there && eye.height !== height) this.#map.setFirstPerson({ ...eye, height });
    if (this.current === pano && this.#source && pano.height !== before) await this.#placeAgain(pano, this.#source);
  }

  /** Ends the walk: the panorama hidden, the camera turning around a point again, above where the eye stood */
  exit(): void {
    this.#leaveStreet();
    this.hide();
  }

  /** The walk's listening stopped, the eye back above the map */
  #leaveStreet(): void {
    this.#stopWalking?.();
    this.#stopWalking = undefined;
    this.#map.setFirstPerson(undefined);
  }
}

/** An image file decoded, its colors as they are */
const decoded = (file: Blob): Promise<ImageBitmap> => createImageBitmap(file, { premultiplyAlpha: 'none' });

/** 360° photos as panoramas, above the ground where they were taken */
const photoPanoramas = (
  map: GeoMap,
  photos: readonly PanoramaPhoto[],
): { list: Panorama[]; source: PanoramaSource } => {
  const above = (photo: PanoramaPhoto) => photo.height ?? 2.5;
  const list = photos.map((photo, index) => ({
    index,
    id: photo.id ?? index,
    lonLat: photo.lonLat,
    // Above the ground there as the relief has it (the ellipsoid without one)
    height: (map.elevationAt(photo.lonLat) ?? 0) + above(photo),
    heading: photo.heading ?? 0,
  }));

  // Their frame east, north, up: the camera turned to the photo's heading
  return {
    list,
    source: {
      rotation: () => identity,
      cameras: (i) => JSON.stringify([panoramaPhotoCamera(photos[i]?.heading ?? 0)]),
      images: (i) => [photos[i]?.url ?? ''],
      height: (i) => {
        const photo = photos[i];
        const ground = photo && map.elevationAt(photo.lonLat);

        return photo && ground !== undefined ? ground + above(photo) : undefined;
      },
    },
  };
};

/** A vehicle's panoramas: their positions and attitudes, the calibration of their cameras, read from their files;
 * `failed` is told the URL of a file that could not be downloaded or read */
const calibratedPanoramas = async (
  map: GeoMap,
  options: PanoramaOptions,
  failed: (url: string) => void,
): Promise<{ list: Panorama[]; source: PanoramaSource }> => {
  const { url, orientationsUrl, calibrationUrl } = options;

  if (url === undefined || orientationsUrl === undefined || calibrationUrl === undefined) {
    throw new Error('isard: panoramas take photos, or url, orientationsUrl and calibrationUrl');
  }

  const file = async <T>(src: string, parse: (text: string) => T): Promise<T> => {
    try {
      return parse(await (await fetchOk(src)).text());
    } catch (error) {
      failed(src);
      throw error;
    }
  };
  const [read, cameras] = await Promise.all([
    file(orientationsUrl, readPanoramaOrientations),
    file(calibrationUrl, readPanoramaCalibrations),
  ]);
  // Any CRS the geodesy module knows: built in, registered by a proj4 definition or computed by the application
  const crs = options.crs ?? read.crs;
  // Their positions back to longitudes and latitudes, and their grid's north there, by the geodesy module
  const lonLats = new Float64Array(read.panoramas.flatMap(({ position: [x, y] }) => [x, y]));

  inverseMany(crs, lonLats);
  const lonLatOf = (i: number): LonLat => [lonLats[2 * i] ?? 0, lonLats[2 * i + 1] ?? 0];
  const gridNorths = Float64Array.from(read.panoramas, (_, i) => gridNorth(crs, lonLatOf(i)));
  // Ten numbers each: the heading from true north, then the frame to east, north, up
  const frames = panoramasToTrueNorth(new Float64Array(read.panoramas.flatMap((p) => p.attitude)), gridNorths);
  const camerasJson = JSON.stringify(cameras);
  // Altitudes above the geoid (NGF-IGN69) in Lambert-93 and the CC zones, as a point cloud's
  const geoid = options.geoid ?? geoidByDefault(crs);
  const list: Panorama[] = read.panoramas.map(({ id, position: [, , altitude] }, index) => {
    const lonLat = lonLatOf(index);

    return {
      index,
      id,
      lonLat,
      height: altitude + (geoid ? map.geoidHeight(lonLat) : 0),
      heading: frames[10 * index] ?? 0,
    };
  });

  return {
    list,
    source: {
      rotation: (i) => (i < list.length ? Array.from(frames.subarray(10 * i + 1, 10 * i + 10)) : identity),
      cameras: () => camerasJson,
      images: (i) =>
        cameras.map((camera) =>
          url.replaceAll('{cameraId}', String(camera.id)).replaceAll('{panoId}', String(list[i]?.id ?? i)),
        ),
    },
  };
};

/** A step of the walk that failed (an image not found): told, the walk going on */
const report = (error: unknown): void => {
  console.warn('isard: panorama', errorWithoutSecrets(error));
};
