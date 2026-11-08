/**
 * Mouse, touch and keyboard controls. Every gesture only updates the camera and asks for a frame: the engine draws at most
 * once per display refresh, whatever the event rate of the device.
 */

import type { GeoMap } from '../map.ts';
import type { Point } from '../types.ts';
import { latitude, mercatorX, mercatorY, RAD } from '../util/geo.ts';
import { clamp } from '../util/math.ts';
import type { Camera } from '../wasm/isard_webgpu.js';

/** Zoom levels per wheel pixel (a mouse notch is about 100 px: 1/3 of a level) */
const WHEEL_RATE = 1 / 300;
/** Time constant of the wheel zoom's easing (ms): the remaining zoom shrinks as `exp(-t / WHEEL_EASE_MS)`, about 150
 * ms to settle whatever the frame rate (a share per frame slowed the zoom down with the frames, the map felt heavy) */
const WHEEL_EASE_MS = 47;
/** Degrees per pixel when rotating or tilting with the mouse */
const ROTATE_RATE = 0.4;
/** Degrees of tilt per CSS pixel two fingers move up or down together (MapLibre's rate) */
const TOUCH_PITCH_RATE = 0.5;
/** CSS pixels a finger moves before a two-finger gesture is told: a tilt or a pinch */
const GESTURE_THRESHOLD = 6;
/** A press that moves less than this (CSS pixels) is a click */
const CLICK_TOLERANCE = 4;
/** Pan speed kept on release, decaying with this time constant (ms) */
const INERTIA_DECAY = 280;

/** CSS pixels per arrow key press */
const KEY_PAN = 100;
/** Degrees per Shift + left or right arrow */
const KEY_BEARING = 15;
/** Degrees per Shift + up or down arrow */
const KEY_PITCH = 10;
/** Duration of the moves made by keys, milliseconds */
const KEY_DURATION = 300;

/** What a key does to the camera: a pan in CSS pixels, a zoom, rotation or tilt step, or facing north */
export type KeyAction = { pan: Point } | { zoom: number } | { bearing: number } | { pitch: number } | { reset: true };

/** The action of a key (`KeyboardEvent.key`), as MapLibre's: arrows pan (with Shift: rotate and tilt), + and - zoom
 * (with Shift: two levels), 0 faces north and levels the view */
export const keyAction = (key: string, shift: boolean): KeyAction | undefined => {
  switch (key) {
    case 'ArrowLeft':
      return shift ? { bearing: -KEY_BEARING } : { pan: [-KEY_PAN, 0] };
    case 'ArrowRight':
      return shift ? { bearing: KEY_BEARING } : { pan: [KEY_PAN, 0] };
    case 'ArrowUp':
      return shift ? { pitch: KEY_PITCH } : { pan: [0, -KEY_PAN] };
    case 'ArrowDown':
      return shift ? { pitch: -KEY_PITCH } : { pan: [0, KEY_PAN] };
    case '+':
    case '=':
      return { zoom: shift ? 2 : 1 };
    case '-':
    case '_':
      return { zoom: shift ? -2 : -1 };
    case '0':
      return { reset: true };
    default:
      return undefined;
  }
};

/** The camera after a key's action: a pan moves the center by that many CSS pixels on screen (the ground in view,
 * turned with the bearing, stretched by the tilt) */
export const keyCamera = (action: KeyAction, camera: Camera): Partial<Camera> => {
  if ('zoom' in action) return { zoom: camera.zoom + action.zoom };
  if ('bearing' in action) return { bearing: camera.bearing + action.bearing };
  if ('pitch' in action) return { pitch: Math.max(0, camera.pitch + action.pitch) };
  if ('reset' in action) return { bearing: 0, pitch: 0 };

  const b = camera.bearing * RAD;
  const [sx, sy] = [action.pan[0], action.pan[1] / Math.max(0.25, Math.cos(camera.pitch * RAD))];
  // Web Mercator units (0 to 1 across the world, y down); the world is 512 CSS pixels at zoom 0
  const world = 512 * 2 ** camera.zoom;
  const dx = (sx * Math.cos(b) - sy * Math.sin(b)) / world;
  const dy = (sx * Math.sin(b) + sy * Math.cos(b)) / world;
  const [lon, lat] = camera.center;
  const x = mercatorX(lon) + dx;
  const y = clamp(mercatorY(lat) + dy, 0, 1);
  const wrapped = ((((x * 360) % 360) + 360) % 360) - 180;

  return { center: [wrapped, latitude(y)] };
};

/** An element that takes the keys typed in it */
const editable = (target: EventTarget | null): boolean => {
  if (!(target instanceof HTMLElement)) return false;

  return target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName);
};

interface Pointer {
  point: Point;
  start: Point;
  button: number;
  rotate: boolean;
  /** How far it moved since the two-finger gesture began (CSS pixels) */
  moved: Point;
}

/**
 * What two fingers do, once both moved (or one far, alone): a tilt if they lie side by side and both move up or down
 * together (as MapLibre and Google Earth take it), else a pinch (zoom, turn, pan); undefined before. A touch screen
 * sends the fingers' moves one after the other: the first one alone tells nothing yet
 */
const twoFingerGesture = (a: Pointer, b: Pointer): 'tilt' | 'pinch' | undefined => {
  const [ma, mb] = [Math.hypot(...a.moved), Math.hypot(...b.moved)];
  const [most, least] = [Math.max(ma, mb), Math.min(ma, mb)];

  if (most < GESTURE_THRESHOLD) return undefined;
  if (least < GESTURE_THRESHOLD / 2 && most < 2 * GESTURE_THRESHOLD) return undefined;

  const sideBySide = Math.abs(a.point[1] - b.point[1]) < Math.abs(a.point[0] - b.point[0]);
  const vertical = (q: Pointer) => Math.abs(q.moved[1]) > 2 * Math.abs(q.moved[0]);
  const together = Math.sign(a.moved[1]) === Math.sign(b.moved[1]);
  const both = Math.min(Math.abs(a.moved[1]), Math.abs(b.moved[1])) >= GESTURE_THRESHOLD / 2;

  return sideBySide && vertical(a) && vertical(b) && together && both ? 'tilt' : 'pinch';
};

export class Interaction {
  private readonly pointers = new Map<number, Pointer>();
  private readonly cleanup: (() => void)[] = [];
  /** The wheel's zoom still to come, around which point, and the time of its last step (none before its first) */
  private wheel: { pending: number; at: Point; last: number | undefined } = { pending: 0, at: [0, 0], last: undefined };
  /** What the two fingers on the map do, once told (`twoFingerGesture`) */
  private gesture: 'tilt' | 'pinch' | undefined;
  /** Recent pan moves, for the release speed: [time, dx, dy] */
  private trail: [number, number, number][] = [];
  private moved = false;
  /** The canvas's place on the page, read once: reading it on every pointer move would force a layout each time.
   * Read again after a resize, a scroll, and when a pointer comes in or goes down */
  private rect: DOMRect | undefined;
  /** A double click zooms in (Shift: out); off while the page takes double clicks (ending a drawing) */
  doubleClickZoom = true;
  /** A drag that turns and tilts goes around what is under the pointer where it starts (else around the center) */
  rotateAroundPointer = true;

  constructor(
    private readonly map: GeoMap,
    options: { keyboard?: boolean } = {},
  ) {
    const canvas = map.canvas;
    const listen = <K extends keyof HTMLElementEventMap>(
      type: K,
      handler: (e: HTMLElementEventMap[K]) => void,
      options?: AddEventListenerOptions,
    ) => {
      canvas.addEventListener(type, handler, options);
      this.cleanup.push(() => canvas.removeEventListener(type, handler));
    };
    const moved = () => {
      this.rect = undefined;
    };

    listen('pointerenter', moved);
    // Scrolls of the page or of any element holding the map
    if (typeof addEventListener === 'function') {
      addEventListener('scroll', moved, { capture: true, passive: true });
      this.cleanup.push(() => removeEventListener('scroll', moved, { capture: true }));
    }
    this.cleanup.push(map.on('resize', moved));
    listen('pointerdown', (e) => {
      this.rect = undefined;
      this.down(e);
    });
    listen('pointermove', (e) => this.move(e));
    listen('pointerup', (e) => this.up(e));
    listen('pointercancel', (e) => this.up(e));
    listen('pointerleave', (e) => {
      if (e.pointerType !== 'mouse') return;
      map.hover(undefined);
      map.emit('leave', {});
    });

    // On the container, the wheel zooms over markers and popups too
    const container = map.getContainer();
    const wheel = (e: WheelEvent) => this.onWheel(e);

    container.addEventListener('wheel', wheel, { passive: false });
    this.cleanup.push(() => container.removeEventListener('wheel', wheel));
    listen('dblclick', (e) => {
      if (this.doubleClickZoom && !this.map.firstPerson) this.zoomBy(e.shiftKey ? -1 : 1, this.local(e));
    });
    listen('contextmenu', (e) => e.preventDefault());
    if (options.keyboard ?? true) {
      // On the container: the keys work with the focus on a marker or a control too
      const key = (e: KeyboardEvent) => this.onKey(e);

      container.addEventListener('keydown', key);
      this.cleanup.push(() => container.removeEventListener('keydown', key));
    }
  }

  destroy(): void {
    this.cleanup.forEach((off) => {
      off();
    });
  }

  /** A gesture holds the map (pointers down): the camera has not stopped moving */
  get active(): boolean {
    return this.pointers.size > 0;
  }

  private local(e: MouseEvent): Point {
    this.rect ??= this.map.canvas.getBoundingClientRect();

    return [e.clientX - this.rect.left, e.clientY - this.rect.top];
  }

  private down(e: PointerEvent): void {
    this.map.canvas.setPointerCapture(e.pointerId);

    const point = this.local(e);
    const rotate = e.button === 2 || e.ctrlKey || e.shiftKey;

    this.pointers.set(e.pointerId, { point, start: point, button: e.button, rotate, moved: [0, 0] });
    // A new gesture: told again from here
    this.gesture = undefined;
    this.pointers.forEach((q) => {
      q.moved = [0, 0];
    });
    // A turn goes around what the pointer grabbed (a roof, a mesh, the relief); a pinch around the center
    if (rotate && this.rotateAroundPointer && this.pointers.size === 1 && !this.map.firstPerson) {
      this.map.engine.setPivot(...point);
    } else {
      this.map.engine.clearPivot();
    }
    this.trail = [];
    this.moved = false;
    // Grabbing the map stops any running animation (inertia, wheel zoom, easeTo)
    this.wheel.pending = 0;
    this.map.animate(undefined);
  }

  private move(e: PointerEvent): void {
    const point = this.local(e);
    const p = this.pointers.get(e.pointerId);

    if (!p) {
      if (e.pointerType === 'mouse') this.map.hover(point);

      return;
    }

    const [dx, dy] = [point[0] - p.point[0], point[1] - p.point[1]];

    if (Math.hypot(point[0] - p.start[0], point[1] - p.start[1]) > CLICK_TOLERANCE) this.moved = true;

    const eye = this.map.firstPerson;

    if (eye) {
      // At street level the drag turns the eye, the scene following the pointer as if grabbed
      const degrees = eye.fov / Math.max(1, this.map.canvas.clientHeight);

      this.map.setFirstPerson({ ...eye, bearing: eye.bearing - dx * degrees, pitch: eye.pitch + dy * degrees });
      p.point = point;

      return;
    }

    const engine = this.map.engine;
    const other = [...this.pointers.values()].find((q) => q !== p);

    p.moved = [p.moved[0] + dx, p.moved[1] + dy];
    if (this.pointers.size === 2 && other) this.gesture ??= twoFingerGesture(p, other);
    if (this.pointers.size === 2 && this.gesture === 'tilt') {
      // Both fingers up or down: the midpoint moves by half of this one's move
      engine.rotate(0, (-dy / 2) * TOUCH_PITCH_RATE);
    } else if (this.pointers.size === 2 && other && this.gesture === 'pinch') {
      // Pinch: zoom by the change of spread, turn by the change of angle, pan by the midpoint
      const before = Math.hypot(p.point[0] - other.point[0], p.point[1] - other.point[1]);
      const after = Math.hypot(point[0] - other.point[0], point[1] - other.point[1]);
      const angle = (q: Point) => Math.atan2(q[1] - other.point[1], q[0] - other.point[0]);
      const mid = (q: Point): Point => [(q[0] + other.point[0]) / 2, (q[1] + other.point[1]) / 2];

      engine.pan(...mid(p.point), ...mid(point));
      if (before > 0 && after > 0) engine.zoomAt(Math.log2(after / before), ...mid(point));
      engine.rotate((-(angle(point) - angle(p.point)) * 180) / Math.PI, 0);
    } else if (this.pointers.size === 2) {
      // Two fingers whose gesture is not told yet: a few pixels left out
    } else if (p.rotate) {
      engine.rotate(-dx * ROTATE_RATE, -dy * ROTATE_RATE);
    } else {
      engine.pan(p.point[0], p.point[1], point[0], point[1]);
      this.trail.push([e.timeStamp, dx, dy]);
    }
    p.point = point;
    this.map.requestRender();
  }

  private up(e: PointerEvent): void {
    const p = this.pointers.get(e.pointerId);

    if (!p) return;
    this.pointers.delete(e.pointerId);
    this.gesture = undefined;
    if (p.rotate) this.map.engine.clearPivot();
    // The next frame sends 'moveend' if the camera stays
    this.map.requestRender();
    if (!this.moved && e.type === 'pointerup' && p.button === 0 && this.pointers.size === 0) {
      this.map.emit('click', { point: p.point, lonLat: this.map.unproject(p.point) });

      return;
    }
    if (!p.rotate && this.pointers.size === 0 && !this.map.firstPerson) this.inertia(e.timeStamp, p.point);
  }

  /** Keeps panning at the release speed (last 50 ms), decaying exponentially */
  private inertia(now: number, from: Point): void {
    const recent = this.trail.filter(([t]) => now - t < 50);
    const first = recent[0];

    if (!first || recent.length < 2) return;

    const span = Math.max(16, now - first[0]);
    let vx = recent.reduce((s, [, dx]) => s + dx, 0) / span;
    let vy = recent.reduce((s, [, , dy]) => s + dy, 0) / span;

    if (Math.hypot(vx, vy) < 0.1) return;

    let last = performance.now();
    let point = from;

    this.map.animate((t) => {
      const dt = Math.min(64, t - last);

      last = t;

      const decay = Math.exp(-dt / INERTIA_DECAY);
      const next: Point = [point[0] + vx * dt, point[1] + vy * dt];

      this.map.engine.pan(point[0], point[1], next[0], next[1]);
      point = next;
      vx *= decay;
      vy *= decay;

      return Math.hypot(vx, vy) > 0.02;
    });
  }

  private onWheel(e: WheelEvent): void {
    e.preventDefault();

    // Lines (Firefox mouse wheels) are about 33 px
    const pixels = e.deltaMode === 1 ? e.deltaY * 33 : e.deltaY;
    const eye = this.map.firstPerson;

    if (eye) {
      // At street level: a narrower or wider field of view
      this.map.setFirstPerson({ ...eye, fov: eye.fov * Math.exp(pixels * 0.001) });

      return;
    }
    this.zoomBy(clamp(-pixels * WHEEL_RATE, -1, 1), this.local(e), e.deltaMode === 0 && Math.abs(pixels) < 40);
  }

  private onKey(e: KeyboardEvent): void {
    if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || editable(e.target)) return;

    const action = keyAction(e.key, e.shiftKey);

    if (!action) return;
    e.preventDefault();

    const eye = this.map.firstPerson;

    if (eye) {
      // At street level the arrows turn the eye
      const turn = { ArrowLeft: [-10, 0], ArrowRight: [10, 0], ArrowUp: [0, 10], ArrowDown: [0, -10] }[e.key];

      if (turn)
        this.map.setFirstPerson({ ...eye, bearing: eye.bearing + (turn[0] ?? 0), pitch: eye.pitch + (turn[1] ?? 0) });

      return;
    }
    this.wheel.pending = 0;

    const reduced = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

    this.map.easeTo(keyCamera(action, this.map.getCamera()), reduced ? 0 : KEY_DURATION);
  }

  /** Smooth zoom around a screen point; touchpads (`direct`) follow the fingers without easing */
  private zoomBy(delta: number, at: Point, direct = false): void {
    if (direct) {
      this.map.engine.zoomAt(delta, at[0], at[1]);
      this.map.requestRender();

      return;
    }
    // Accumulate: a second notch before the end of the first one adds to it
    if (this.wheel.pending === 0) this.wheel.last = undefined;
    this.wheel.pending += delta;
    this.wheel.at = at;
    this.map.animate((now) => {
      // The share of the remaining zoom this frame's time takes: the first step a frame's at 60 Hz (the event may come
      // after the frame's time), a frame at most 64 ms (a stall jumps no further)
      const dt = this.wheel.last === undefined ? 1000 / 60 : Math.min(64, Math.max(0, now - this.wheel.last));
      const share = 1 - Math.exp(-dt / WHEEL_EASE_MS);
      const step = Math.abs(this.wheel.pending) < 0.002 ? this.wheel.pending : this.wheel.pending * share;

      this.wheel.last = now;
      this.wheel.pending -= step;
      this.map.engine.zoomAt(step, this.wheel.at[0], this.wheel.at[1]);

      return this.wheel.pending !== 0;
    });
  }
}
