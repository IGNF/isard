/** A video in the scene (`GeoMap.addVideo`), thrown onto it from a camera or laid on a quad: its frames copied to the
 * engine as they come, its camera or its corners given to it (a drone video's metadata, the engine taking each frame's
 * camera from it at the video's time), set again in a new engine. */

import { type InScene, type SceneHost, type SceneTarget, sceneTarget } from '../map/in-scene.ts';
import { type KlvFrame, type ProjectorCamera, parseKlv } from '../map/module.api.ts';
import { request } from '../util/fetch.ts';
import { checkUrl } from '../util/requests.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A corner of a quad in space: where it stands, and metres above the ground under the quad's middle (default 0) */
export type QuadCorner = [lon: number, lat: number, height?: number];

/** The four corners of a quad, from the image's top left, clockwise: a rectangle (a screen, a façade), or a quad in a
 * plane, the image laid on it in perspective */
export type QuadCorners = [topLeft: QuadCorner, topRight: QuadCorner, bottomRight: QuadCorner, bottomLeft: QuadCorner];

/** Where a video is in the scene: thrown from a camera, or laid on a quad */
export type VideoPlace =
  | {
      /** The camera it is thrown from: on the relief, the 3D Tiles, the extrusions and the models it sees, hidden
       * where it does not see */
      camera: ProjectorCamera;
      corners?: never;
      klv?: never;
    }
  | {
      /** The quad it is laid on, hidden behind what stands before it */
      corners: QuadCorners;
      camera?: never;
      klv?: never;
    }
  | {
      /** Its metadata (MISB ST 0601), each frame thrown from the camera it was taken from as the video plays: the
       * video's own MPEG-TS file or a stream of KLV packets (a URL, its bytes), or the packets read (`parseKlv`) */
      klv: string | ArrayBuffer | Uint8Array | readonly KlvFrame[];
      camera?: never;
      corners?: never;
    };

export type VideoOptions = VideoPlace & {
  /** The video: an element of the page (its source a file, an HLS or WebRTC stream), or a URL played muted and looping.
   * From another origin, it must allow it (CORS) */
  video: HTMLVideoElement | string;
  /** 0 to 1 (default 1) */
  opacity?: number;
};

/** `HTMLMediaElement.HAVE_CURRENT_DATA`: a frame to copy */
const HAVE_CURRENT_DATA = 2;

/** A frame callback of the element, where it has them */
type FrameCallback = (callback: () => void) => number;

/** A video in the scene: its element (play it, pause it, seek it as any video), its camera or its quad, its opacity */
export class Video implements InScene {
  /** The video element: the page's, or the one made for the URL */
  readonly element: HTMLVideoElement;
  private place: VideoPlace;
  private opacity: number;
  private id = -1;
  /** The engine's calls for it, a projector's or a quad's; none while it has no engine */
  private target: SceneTarget | undefined;
  private readonly host: SceneHost;
  /** The element made here (for a URL), let go with the video */
  private readonly owned: boolean;
  private stopFrames: (() => void) | undefined;
  /** Its metadata's packets, once read (`klv`) */
  private frames: readonly KlvFrame[] | undefined;

  /** @internal */
  constructor(host: SceneHost, { video, opacity = 1, ...place }: VideoOptions) {
    this.host = host;
    this.place = place;
    this.opacity = opacity;
    this.owned = typeof video === 'string';
    this.element = typeof video === 'string' ? playing(video) : video;
    this.element.addEventListener('loadedmetadata', this.sendPlace);
    if ('klv' in place && place.klv !== undefined) this.read(place.klv);
  }

  /** The packets of its metadata, as soon as they are read (fetched first from a URL) */
  get klv(): readonly KlvFrame[] | undefined {
    return this.frames;
  }

  /** Its metadata read, its frames thrown from its cameras as it plays */
  private read(klv: NonNullable<Extract<VideoPlace, { klv: unknown }>['klv']>): void {
    const frames = (bytes: ArrayBuffer | Uint8Array) => {
      this.frames = parseKlv(bytes);
      this.sendFrames();
    };

    if (typeof klv === 'string') {
      void request(klv)
        .then((response) => response.arrayBuffer())
        .then(frames)
        .catch(() => {});
    } else if (klv instanceof ArrayBuffer || klv instanceof Uint8Array) {
      frames(klv);
    } else {
      this.frames = klv;
    }
  }

  /** Its metadata given to the engine, which takes each frame's camera from it (aimed at the relief it has) */
  private sendFrames(): void {
    if (!this.target || this.target.quad || this.id < 0 || !this.frames || this.place.klv === undefined) return;
    this.target.engine.setProjectorKlv(this.id, JSON.stringify(this.frames));
    this.sendTime();
  }

  /** The video's time shown, its camera then the one of its metadata */
  private sendTime(): void {
    if (!this.target || this.target.quad || this.id < 0) return;
    this.target.engine.setProjectorTime(this.id, this.element.currentTime);
    this.host.requestRender();
  }

  /** Moves the camera, or turns it (a video on a quad then thrown from it) */
  setCamera(camera: ProjectorCamera): void {
    this.moveTo({ camera });
  }

  /** Moves the quad's corners (a video thrown from a camera then laid on it) */
  setCorners(corners: QuadCorners): void {
    this.moveTo({ corners });
  }

  /** 0 to 1 */
  setOpacity(opacity: number): void {
    this.opacity = opacity;
    this.sendPlace();
  }

  /** Takes the video off the map (the element made for a URL stopped) */
  remove(): void {
    this.detach();
    this.element.removeEventListener('loadedmetadata', this.sendPlace);
    if (this.owned) {
      this.element.pause();
      this.element.removeAttribute('src');
      this.element.load();
    }
    this.host.forget(this);
  }

  /** @internal Given to `engine`, a new one (the GPU lost and given back) or the first: its frames copied as they come */
  attach(engine: Engine): void {
    this.detach();

    const target = sceneTarget(engine, isQuad(this.place));

    this.target = target;
    this.id = target.add(this.json(), this.opacity);
    this.sendFrames();
    this.stopFrames = onFrames(this.element, () => {
      if (this.element.readyState < HAVE_CURRENT_DATA) return;
      // Its camera at this frame's time, from its metadata
      if (this.frames && this.place.klv !== undefined) this.sendTime();
      this.target?.image(this.id, this.element);
    });
  }

  /** @internal */
  drop(): void {
    this.stopFrames?.();
    this.stopFrames = undefined;
    this.target = undefined;
    this.id = -1;
  }

  private detach(): void {
    if (this.target && this.id >= 0) this.target.remove(this.id);
    this.drop();
  }

  /** Its new place: given to the engine as it stands, or anew from a camera to a quad or back */
  private moveTo(place: VideoPlace): void {
    // A drone video given a camera or a quad: its metadata let go of in a new projector
    const fromKlv = this.place.klv !== undefined;

    this.place = place;
    if (this.target && (isQuad(place) !== this.target.quad || fromKlv)) {
      this.attach(this.target.engine);
      this.host.requestRender();
    } else {
      this.sendPlace();
    }
  }

  private readonly sendPlace = (): void => {
    if (!this.target || this.id < 0) return;
    this.target.set(this.id, this.json(), this.opacity);
    this.host.requestRender();
  };

  /** Its place as the engine takes it (JSON): a quad's corners, or the camera (none for a drone video's: its metadata's
   * then) */
  private json(): string {
    return JSON.stringify(isQuad(this.place) ? this.place.corners : (this.place.camera ?? null));
  }
}

const isQuad = (place: VideoPlace): place is Extract<VideoPlace, { corners: QuadCorners }> =>
  place.corners !== undefined;

/** A video element for `url`, muted and looping, playing as soon as it can */
const playing = (url: string): HTMLVideoElement => {
  const video = document.createElement('video');

  video.crossOrigin = 'anonymous';
  video.muted = true;
  video.loop = true;
  video.playsInline = true;
  video.autoplay = true;
  checkUrl(url);
  video.src = url;
  void video.play().catch(() => {});

  return video;
};

/** Calls `frame` at each new frame of the video (`requestVideoFrameCallback`; where the browser has none, at each
 * animation frame while it plays) and once its first frame is there; the function returned stops it */
const onFrames = (video: HTMLVideoElement, frame: () => void): (() => void) => {
  const callback: unknown = Reflect.get(video, 'requestVideoFrameCallback');
  const request: FrameCallback | undefined =
    typeof callback === 'function' ? (next) => callback.call(video, next) : undefined;
  let stopped = false;
  const next = () => {
    if (stopped) return;
    if (request || !video.paused) frame();
    if (request) request(next);
    else requestAnimationFrame(next);
  };
  const first = () => frame();

  video.addEventListener('loadeddata', first);
  video.addEventListener('seeked', first);
  if (request) request(next);
  else requestAnimationFrame(next);
  frame();

  return () => {
    stopped = true;
    video.removeEventListener('loadeddata', first);
    video.removeEventListener('seeked', first);
  };
};
