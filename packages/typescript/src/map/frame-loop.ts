/**
 * The frame loop of a map: frames drawn on demand only (an idle map costs nothing), the running animation stepped in
 * each, and the events of a frame sent with it: the camera's moves, the pointer's position (coalesced to one per
 * frame, so the values computed for it are drawn in the same frame), 'render', and 'idle' once everything is loaded.
 */

import type { Camera, Engine } from '../generated/wasm/isard_webgpu.js';
import type { Point } from '../types.ts';
import { report } from '../util/report.ts';
import type { MapListeners } from './events.ts';

/** A step of an application's own animation (`map.animate`) at `now` (ms, the frame's time): false once done. The
 * gestures' inertia, the wheel, the keys and the camera's flights are the engine's (`isard_map::navigation`) */
export type Step = (now: number) => boolean;

/** What the frame loop needs of its map */
export interface FrameHost {
  /** The map's engine of the moment */
  engine(): Engine;
  /** The map's camera */
  camera(): Camera;
  /** The GPU device is lost: nothing is drawn */
  lost(): boolean;
  /** The pointer or the keys are moving the camera: no 'moveend' yet */
  interacting(): boolean;
  /** Work the page waits on for what it draws (the vector tiles cut in the workers, uploaded over frames): not idle */
  working(): boolean;
  /** A frame starts, at the page's time `now`; the frame before took `pageMs` on the main thread */
  starting(now: number, pageMs: number): void;
  /** The frame is drawn: what follows it (the overlays placed, the hover picking asked for at `hovered`) */
  drawn(hovered: Point | undefined): void;
}

/** A frame drawn, as a report sees it (`watch`): when, the engine's time on the main thread (ms), and whether it
 * changed nothing (the camera still, nothing loading, no animation) */
export interface DrawnFrame {
  now: number;
  ms: number;
  still: boolean;
}

/** What a refresh may come short of the cap's beat and still be drawn in (ms): the page's frame times jitter */
const BEAT_SLACK_MS = 1;

/** The frames of a map, asked for and drawn */
export class FrameLoop {
  private readonly host: FrameHost;
  private readonly listeners: MapListeners;
  /** Frame asked for, 0 if none */
  private requested = 0;
  /** The time of the page's frame the map last drew in (its `requestAnimationFrame` time) */
  private drawnAt = Number.NaN;
  /** The least time between two frames drawn (`targetFrameRate`, ms), 0 for the display's rate */
  #interval = 0;
  /** The cap's last beat (ms): the time of the page's frame drawn in, less what that frame came late by */
  private beatAt = Number.NEGATIVE_INFINITY;
  /** The page's frame the last beat fell on */
  private beatFrame = Number.NaN;
  /** A frame runs and the engine has not drawn yet: what changes now is in that frame */
  private beforeDrawing = false;
  /** The time the last frame took on the main thread (ms), its listeners' included */
  private pageMs = 0;
  private animation: Step | undefined;
  /** The pointer's position for the next frame */
  private hoverPoint: Point | undefined;
  /** A frame told the camera's place already: the next move is one */
  private told = false;
  /** The camera moved since the last 'moveend' */
  private moving = false;
  #settled = false;
  /** What the next frame does before it is drawn (`beforeNext`) */
  private readonly waiting = new Set<() => void>();
  /** Told of each frame drawn (`watch`) */
  private readonly watchers = new Set<(frame: DrawnFrame) => void>();

  /** `listeners`: the map's, told of the frame's events */
  constructor(host: FrameHost, listeners: MapListeners) {
    this.host = host;
    this.listeners = listeners;
  }

  /** The last frame found everything loaded ('idle' sent) */
  get settled(): boolean {
    return this.#settled;
  }

  /** The least time between two frames drawn (ms), 0 for none */
  get interval(): number {
    return this.#interval;
  }

  /** The frames a second drawn at most (`GeoMap.setTargetFrameRate`); undefined, 0 or less: the display's rate */
  setTargetFrameRate(rate: number | undefined): void {
    this.#interval = rate !== undefined && rate > 0 && Number.isFinite(rate) ? 1000 / rate : 0;
  }

  /** Whether the map draws in the page's frame `now`: on each one without a target, else on those that fall on its
   * beat, as Cesium's render loop (what one came late by taken off the next wait, so 60 on a 144 Hz display averages
   * 60), a refresh a little early counted on time. The same answer all along a page's frame: the animations of their
   * own (the clock, flows, models' clips) step in the frames drawn only */
  due(now: number): boolean {
    if (this.#interval === 0 || now === this.beatFrame) return true;

    const elapsed = now - this.beatAt;

    if (elapsed < this.#interval - BEAT_SLACK_MS) return false;
    // What it came late by taken off the next wait, as Cesium's `now - delta % interval`, but a refresh a little early
    // is not late by nearly a beat, and after a still map the beats start again from now (the modulo would start them
    // anywhere: the second frame one refresh after the first)
    this.beatAt = now - (elapsed < 2 * this.#interval ? Math.max(0, elapsed - this.#interval) : 0);
    this.beatFrame = now;

    return true;
  }

  /** Asks for a frame; several calls before the next frame draw it once */
  request(): void {
    // Changed before the frame under way is drawn (an animation's step, a 'hover' listener): it shows them. Changed
    // after (a 'move', 'moveend' or 'render' listener): another frame. Nothing is drawn without a device
    if (this.beforeDrawing || this.host.lost()) return;
    this.requested ||= requestAnimationFrame((now) => this.frame(now));
  }

  /** Asks for a frame that sends 'idle' once everything is loaded, even if the last one already did: the waiters of
   * `whenIdle` on a map already idle (else no frame would change from loading to loaded, and none would send it) */
  requestIdle(): void {
    this.#settled = false;
    this.request();
  }

  /** Runs `step` every frame until it returns false; replaces the running animation */
  animate(step: Step | undefined): void {
    // The page's animation takes the camera from the engine's flight
    this.host.engine().stopFlight();
    this.animation = step;
    this.request();
  }

  /** The pointer's position for the next frame (undefined: none) */
  hover(point: Point | undefined): void {
    this.hoverPoint = point;
  }

  /** Runs `run` as the next frame is about to be drawn, once however often it is given until then; asks for no frame */
  beforeNext(run: () => void): void {
    this.waiting.add(run);
  }

  /** Runs what waits for the next frame, and what that asks to wait for it too; an error there is reported, the frame
   * drawn all the same */
  runWaiting(): void {
    for (const run of this.waiting) {
      this.waiting.delete(run);
      try {
        run();
      } catch (error) {
        report(error);
      }
    }
  }

  /** Tells `watcher` of each frame drawn until the end returned */
  watch(watcher: (frame: DrawnFrame) => void): () => void {
    this.watchers.add(watcher);

    return () => this.watchers.delete(watcher);
  }

  /** Draws now the frame asked for during the page's frame `now` (the map's clock stepped in it, a layer changed),
   * unless the map already drew in that frame or the frame is off the cap's beat: what changed shows in this frame, not
   * the next */
  flush(now: number): void {
    if (this.requested === 0 || this.drawnAt === now || !this.due(now)) return;
    cancelAnimationFrame(this.requested);
    this.frame(now);
  }

  /** Draws a frame now, in place of the one asked for (a resized canvas is cleared: waiting one frame would flash) */
  drawNow(): void {
    cancelAnimationFrame(this.requested);
    this.frame(performance.now(), false);
  }

  /** Cancels the frame asked for (the device is lost); a new one can be asked for */
  cancel(): void {
    cancelAnimationFrame(this.requested);
    this.requested = 0;
  }

  /** Cancels the frame asked for, for good (the map is destroyed): it stays marked as asked for */
  stop(): void {
    cancelAnimationFrame(this.requested);
  }

  /** `paced`: drawn only on the cap's beat */
  private frame(now: number, paced = true): void {
    this.requested = 0;
    // Off the cap's beat: the frame asked for waits for the next refresh
    if (paced && !this.due(now)) {
      this.request();

      return;
    }
    this.drawnAt = now;

    const start = performance.now();

    try {
      this.beforeDrawing = true;
      this.host.starting(now, this.pageMs);
      this.draw(now);
    } finally {
      // Whatever throws in a frame, the next ones are still drawn
      this.beforeDrawing = false;
      this.pageMs = performance.now() - start;
    }
  }

  /** The camera's moves of the frame just drawn ('movestart', 'move', 'moveend'), from the camera it drew (a flight's
   * step included): whether it moved */
  private tellMoves(flying: boolean): boolean {
    const { host, listeners } = this;
    const moved = host.engine().cameraMoved();

    if (moved) {
      const camera = host.camera();

      // The first frame is no move
      if (!this.moving && this.told) {
        this.moving = true;
        listeners.emit('movestart', camera);
      }
      this.told = true;
      listeners.emit('move', camera);
    } else if (this.moving && !this.animation && !flying && !host.interacting()) {
      this.moving = false;
      listeners.emit('moveend', host.camera());
    }

    return moved;
  }

  private draw(now: number): void {
    // A flight started since (`flyTo`, `easeTo`, `fitBounds`) replaces the page's animation, as `animate` replaces
    // the flight: the animation's next `setCamera` would stop it
    if (this.animation && this.host.engine().flying()) this.animation = undefined;
    if (this.animation && !this.animation(now)) this.animation = undefined;

    const { host, listeners } = this;

    // Values for the pointer position are computed before drawing, in the same frame
    const hovered = this.hoverPoint;

    if (hovered) {
      this.hoverPoint = undefined;
      // The position under the pointer for its listeners only (a 'hoverfeature' alone does not need it)
      if (listeners.has('hover')) {
        listeners.emit('hover', { point: hovered, lonLat: host.engine().ground(hovered[0], hovered[1]) });
      }
    }

    this.runWaiting();

    const t0 = performance.now();

    // From here a frame asked for is the next one: by the engine as it draws (uploads past the frame budget, fades), by
    // the listeners told after
    this.beforeDrawing = false;
    const loading = host.engine().render();

    const ms = performance.now() - t0;
    // The engine's flight moved the camera in this frame and goes on in the next
    const flying = host.engine().flying();

    const moved = this.tellMoves(flying);

    host.drawn(hovered);
    listeners.emit('render', { ms });
    if (this.watchers.size > 0) {
      const frame = { now, ms, still: !moved && !loading && !this.animation && !flying && !host.working() };

      this.watchers.forEach((watcher) => {
        watcher(frame);
      });
    }
    // A move goes on until a frame finds the camera still: that frame sends 'moveend'
    if (this.animation || flying || (moved && this.moving)) this.request();
    // Idle: nothing loading (nor the page's work for what it draws), no animation, no frame asked for (uploads
    // waiting, fades, listeners)
    if (loading || host.working() || this.animation || flying || this.requested !== 0) {
      this.#settled = false;
    } else if (!this.#settled) {
      this.#settled = true;
      listeners.emit('idle', {});
    }
  }
}
