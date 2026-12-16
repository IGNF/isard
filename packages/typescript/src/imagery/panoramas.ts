/**
 * Street-level panoramas projected onto the scene around the panorama shown: the oriented images of a vehicle's
 * cameras around each of its positions (Stereopolis, the iTowns immersive examples: their positions and attitudes as
 * GeoJSON points, Lambert-93 by default, altitudes NGF-IGN69 raised by the RAF20 geoid onto the IGN relief; the
 * calibration of the cameras as JSON, rotation and position in the panorama frame, intrinsics, MicMac's radial
 * distortion; the images from a URL template with `{cameraId}` and `{panoId}`), or 360° photos (`photos`: one
 * equirectangular image each, where it was taken and the way its middle faces: Panoramax's).
 *
 * ```ts
 * const panoramas = await map.addPanoramas({ url, orientationsUrl, calibrationUrl });
 * await panoramas.show(panoramas.nearest([2.3345, 48.8505]).index);
 * ```
 */
import { gridNorth, inverseMany } from '../geodesy/geodesy.api.ts';
import type { FirstPersonView, LonLat } from '../types.ts';
import { fetchOk } from '../util/fetch.ts';
import {
  panoramaAhead,
  panoramaEyeHeight,
  panoramaNearest,
  panoramaPhotoCamera,
  panoramasToTrueNorth,
  readPanoramaCalibrations,
  readPanoramaOrientations,
} from './module.api.ts';

/** What the panoramas of either kind take */
interface PanoramaLook {
  /** Radius of the sphere around the panorama its images are a backdrop on, metres (default 1000) */
  backgroundDistance?: number;
  /** 0-1 (default 1) */
  opacity?: number;
}

/** A 360° photo (an equirectangular image): where it was taken and the way its middle faces */
export interface PanoramaPhoto {
  /** Its image (JPEG, PNG), its middle the photo's `heading`, its top straight up */
  url: string;
  lonLat: LonLat;
  /** Degrees clockwise from north of its middle (0 by default) */
  heading?: number;
  /** Metres of its camera above the ground (2.5 by default) */
  height?: number;
  id?: number | string;
}

/** 360° photos as panoramas (`photos`, in the order of their walk) */
export interface PhotoPanoramaOptions extends PanoramaLook {
  photos: readonly PanoramaPhoto[];
}

/** A vehicle's calibrated cameras around each of its positions (Stereopolis) */
export interface CalibratedPanoramaOptions extends PanoramaLook {
  /** URL of an image: `{cameraId}` and `{panoId}` replaced by a camera's id and a panorama's */
  url: string;
  /** GeoJSON points: each panorama's position, and its `id`, `heading`, `pitch`, `roll` (degrees, in the CRS's grid)
   * in properties */
  orientationsUrl: string;
  /** JSON array of the cameras: `id`, `rotation` (row-major), `position`, `projection`, `size`, `distortion` */
  calibrationUrl: string;
  /** CRS of the positions (default the GeoJSON's `crs` member, else `EPSG:2154`) */
  crs?: string;
  /** Altitudes above the geoid (NGF-IGN69), raised by the RAF20 geoid onto the IGN relief (default true in
   * Lambert-93) */
  geoid?: boolean;
}

export type PanoramaOptions = CalibratedPanoramaOptions | PhotoPanoramaOptions;

/** A panorama: where it is and which way the vehicle faced */
export interface Panorama {
  index: number;
  id: number | string;
  lonLat: LonLat;
  /** Metres above the ellipsoid */
  height: number;
  /** Degrees clockwise from north */
  heading: number;
}

/** What the map gives the panoramas */
export interface PanoramaHost {
  setPanorama(
    lon: number,
    lat: number,
    height: number,
    rotation: Float64Array,
    /** JSON: the `CameraCalibration`s */
    cameras: string,
    radius: number,
    opacity: number,
  ): void;
  /** Takes `image`: the engine closes it once copied */
  setPanoramaImage(index: number, image: ImageBitmap): void;
  clearPanorama(): void;
  geoidHeight(lon: number, lat: number): number;
  /** The street-level eye, and setting it (undefined: back to the camera turning around a point) */
  firstPerson(): Readonly<Required<FirstPersonView>> | undefined;
  setFirstPerson(view: FirstPersonView | undefined): void;
  elevationAt(lonLat: LonLat): number | undefined;
  /** Resolves once the map has loaded and drawn everything in view */
  whenIdle(): Promise<void>;
  /** Follows the clicks on the map (with the ground clicked), the keys typed on it and its wheel (taken from the
   * map's own); returns what stops */
  listen(
    click: (lonLat: LonLat | undefined) => void,
    key: (e: KeyboardEvent) => void,
    wheel: (e: WheelEvent) => void,
  ): () => void;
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
}

/** The panoramas of a set, one shown at a time */
export class Panoramas {
  /** The panorama shown, if any */
  current: Panorama | undefined;
  private shown = 0;
  /** @internal What forgets it once it is removed (the map's sets of panoramas) */
  readonly whenRemoved: (() => void)[] = [];

  /** The panoramas' positions, longitude and latitude each, as the walk's functions take them */
  private readonly positions: Float64Array;

  /** @internal */
  constructor(
    private readonly host: PanoramaHost,
    private readonly look: Required<PanoramaLook>,
    readonly list: readonly Panorama[],
    private readonly source: PanoramaSource,
  ) {
    this.positions = Float64Array.from(list.flatMap((p) => p.lonLat));
  }

  /** The panorama nearest to a position */
  nearest(lonLat: LonLat): Panorama | undefined {
    return this.list[panoramaNearest(this.positions, lonLat)];
  }

  /** Shows a panorama (its index in `list`): projected as soon as its first image arrives, the others after */
  async show(index: number): Promise<void> {
    const pano = this.list[index];

    if (!pano) return;

    const shown = ++this.shown;
    // The images of the panorama shown before: no longer downloaded nor decoded
    const controller = new AbortController();

    this.loading?.abort();
    this.loading = controller;
    this.current = pano;

    const { backgroundDistance, opacity } = this.look;

    this.host.setPanorama(
      pano.lonLat[0],
      pano.lonLat[1],
      pano.height,
      Float64Array.from(this.source.rotation(index)),
      this.source.cameras(index),
      backgroundDistance,
      opacity,
    );
    const images = Promise.all(
      this.source.images(index).map(async (src, k) => {
        const response = await fetchOk(src, { signal: controller.signal });

        const blob = await response.blob();

        if (controller.signal.aborted) return;

        const image = await createImageBitmap(blob, { premultiplyAlpha: 'none' });

        // Another panorama shown since: this image is not its. The engine takes it (closes it once copied)
        if (shown === this.shown) this.host.setPanoramaImage(k, image);
        else image.close();
      }),
    );

    // Another panorama shown, or this one hidden, meanwhile: not a failure
    await images.catch((error: unknown) => {
      if (!controller.signal.aborted) throw error;
    });
  }

  /** The downloads of the panorama shown, aborted by the next one shown or by `hide` */
  private loading: AbortController | undefined;

  /** Hides the panorama shown */
  hide(): void {
    this.shown++;
    this.loading?.abort();
    this.current = undefined;
    this.host.clearPanorama();
  }

  /** Stops the walk (`enter`) */
  private stopWalking: (() => void) | undefined;

  /**
   * Street-level walk from panorama to panorama (the iTowns immersive view): the eye on a panorama, the drag
   * turning it; a click goes to the panorama nearest to the clicked point, the wheel to the nearest one ahead (or
   * behind), Z and S (or Page Up and Page Down) to the next and the previous ones. Starts on the panorama `index`,
   * else the one nearest to `near`
   */
  async enter(start: { index?: number; near?: LonLat } = {}): Promise<void> {
    const first = start.index ?? (start.near && this.nearest(start.near)?.index) ?? 0;

    this.stopWalking?.();
    this.stopWalking = this.host.listen(
      (lonLat) => {
        const target = lonLat && this.nearest(lonLat);

        if (target && target !== this.current) this.go(target.index).catch(report);
      },
      (e) => {
        const step = { z: 1, Z: 1, PageUp: 1, s: -1, S: -1, PageDown: -1 }[e.key];

        if (!step || !this.current) return;
        e.preventDefault();
        this.go((this.current.index + step + this.list.length) % this.list.length).catch(report);
      },
      (e) => {
        // One step per notch, the next ones once it is shown
        if (this.moving || e.deltaY === 0) return;

        const target = this.ahead(e.deltaY < 0);

        if (target) {
          this.moving = true;
          this.go(target.index)
            .catch(report)
            .finally(() => {
              this.moving = false;
            });
        }
      },
    );
    await this.go(first, this.list[first]?.heading);
  }

  /** A step of the wheel under way */
  private moving = false;

  /** The nearest panorama ahead of the eye (within 60° of where it looks), or behind it */
  ahead(forward = true): Panorama | undefined {
    const eye = this.host.firstPerson();
    const here = this.current;

    if (!eye || !here) return undefined;

    return this.list[panoramaAhead(this.positions, here.index, eye.bearing, forward)];
  }

  /** Goes to a panorama during the walk, the eye looking the same way (or `bearing`) */
  async go(index: number, bearing?: number): Promise<void> {
    const pano = this.list[index];

    if (!pano) return;

    const eye = this.host.firstPerson();

    this.host.setFirstPerson({
      lonLat: pano.lonLat,
      // The eye at the panorama's cameras, above the ground there
      height: panoramaEyeHeight(pano.height, this.host.elevationAt(pano.lonLat)),
      bearing: bearing ?? eye?.bearing ?? pano.heading,
      ...(eye ? { pitch: eye.pitch, fov: eye.fov } : {}),
    });
    this.followRelief(pano).catch(report);
    await this.show(index);
  }

  /**
   * Keeps the eye at the panorama's cameras while the relief under it refines: the eye's height counts from the ground
   * the map has loaded, of which a walk entered right after the map was made, or a street first seen from afar, gets
   * the finer tiles only later. Once the map has loaded what it shows (`RELIEF_WAIT_MS` at most: a map drawing a video
   * never goes idle), the height is set again from the ground then, if the eye is still on that panorama.
   */
  private async followRelief(pano: Panorama): Promise<void> {
    await Promise.race([this.host.whenIdle(), new Promise((resolve) => setTimeout(resolve, RELIEF_WAIT_MS))]);

    const eye = this.host.firstPerson();
    const height = panoramaEyeHeight(pano.height, this.host.elevationAt(pano.lonLat));
    // The eye's place comes back through the map's projection: equal to about a millimetre
    const there = eye && Math.hypot(eye.lonLat[0] - pano.lonLat[0], eye.lonLat[1] - pano.lonLat[1]) < 1e-8;

    if (eye && there && eye.height !== height) this.host.setFirstPerson({ ...eye, height });
  }

  /** Ends the walk: the panorama hidden, the camera turning around a point again, above where the eye stood */
  exit(): void {
    this.stopWalking?.();
    this.stopWalking = undefined;
    this.hide();
    this.host.setFirstPerson(undefined);
  }

  /** Removes the panoramas from the map: the walk ended (the eye back above the map), the panorama shown hidden */
  remove(): void {
    if (this.stopWalking) this.exit();
    else this.hide();
    this.whenRemoved.splice(0).forEach((forget) => {
      forget();
    });
  }
}

/** Loads a set of panoramas: a vehicle's (their positions and attitudes, the calibration of their cameras), or 360°
 * photos */
export const loadPanoramas = async (host: PanoramaHost, options: PanoramaOptions): Promise<Panoramas> => {
  const look = { backgroundDistance: options.backgroundDistance ?? 1000, opacity: options.opacity ?? 1 };

  if ('photos' in options) {
    const photos = options.photos;
    const list = photos.map((photo, index) => ({
      index,
      id: photo.id ?? index,
      lonLat: photo.lonLat,
      // Above the ground there as the relief has it (the ellipsoid without one)
      height: (host.elevationAt(photo.lonLat) ?? 0) + (photo.height ?? 2.5),
      heading: photo.heading ?? 0,
    }));
    // Their frame east, north, up: the camera turned to the photo's heading
    return new Panoramas(host, look, list, {
      rotation: () => identity,
      cameras: (i) => JSON.stringify([panoramaPhotoCamera(photos[i]?.heading ?? 0)]),
      images: (i) => [photos[i]?.url ?? ''],
    });
  }

  const text = async (src: string) => (await fetchOk(src)).text();
  const [orientations, calibrations] = await Promise.all([text(options.orientationsUrl), text(options.calibrationUrl)]);
  const read = readPanoramaOrientations(orientations);
  // Any CRS the geodesy module knows: built in, registered by a proj4 definition or computed by the application
  const crs = options.crs ?? read.crs;
  // Their positions back to longitudes and latitudes, and their grid's north there, by the geodesy module
  const lonLats = new Float64Array(read.panoramas.flatMap(({ position: [x, y] }) => [x, y]));

  inverseMany(crs, lonLats);
  const lonLatOf = (i: number): LonLat => [lonLats[2 * i] ?? 0, lonLats[2 * i + 1] ?? 0];
  const gridNorths = Float64Array.from(read.panoramas, (_, i) => gridNorth(crs, lonLatOf(i)));
  // Ten numbers each: the heading from true north, then the frame to east, north, up
  const frames = panoramasToTrueNorth(new Float64Array(read.panoramas.flatMap((p) => p.attitude)), gridNorths);
  const cameras = readPanoramaCalibrations(calibrations);
  const camerasJson = JSON.stringify(cameras);
  // Altitudes above the geoid in Lambert-93 (NGF-IGN69)
  const geoid = options.geoid ?? /2154/.test(crs);
  const list: Panorama[] = read.panoramas.map(({ id, position: [, , altitude] }, index) => {
    const lonLat = lonLatOf(index);

    return {
      index,
      id,
      lonLat,
      height: altitude + (geoid ? host.geoidHeight(...lonLat) : 0),
      heading: frames[10 * index] ?? 0,
    };
  });

  return new Panoramas(host, look, list, {
    rotation: (i) => (i < list.length ? Array.from(frames.subarray(10 * i + 1, 10 * i + 10)) : identity),
    cameras: () => camerasJson,
    images: (i) =>
      cameras.map((camera) =>
        options.url.replaceAll('{cameraId}', String(camera.id)).replaceAll('{panoId}', String(list[i]?.id ?? i)),
      ),
  });
};

/** A step of the walk that failed (an image not found): told, the walk going on */
const report = (error: unknown): void => {
  console.warn('isard: panorama', error);
};
