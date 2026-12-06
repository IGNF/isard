/**
 * Mouse, touch and keyboard controls. Every gesture only updates the camera and asks for a frame: the engine draws at most
 * once per display refresh, whatever the event rate of the device.
 */

import type { GeoMap } from '../map.ts';
import type { Gestures, Point } from '../types.ts';

/** Degrees per pixel when rotating or tilting with the mouse */
const ROTATE_RATE = 0.4;
/** Degrees of tilt per CSS pixel two fingers move up or down together (MapLibre's rate) */
const TOUCH_PITCH_RATE = 0.5;
/** CSS pixels a finger moves before a two-finger gesture is told: a tilt or a pinch */
const GESTURE_THRESHOLD = 6;
/** A press that moves less than this (CSS pixels) is a click */
const CLICK_TOLERANCE = 4;
/** Every gesture on, at its speed (`Gestures`) */
export const DEFAULT_GESTURES: Required<Gestures> = {
  dragPan: true,
  dragRotate: true,
  rotateAroundPointer: true,
  scrollZoom: true,
  doubleClickZoom: true,
  touch: true,
  keyboard: true,
  inertia: true,
  zoomSpeed: 1,
  rotateSpeed: 1,
  flySpeed: 1,
};

/** Every gesture off: a map that is not `interactive` */
export const NO_GESTURES: Partial<Required<Gestures>> = {
  dragPan: false,
  dragRotate: false,
  scrollZoom: false,
  doubleClickZoom: false,
  touch: false,
  keyboard: false,
  inertia: false,
};

/** An element that takes the keys typed in it */
const editable = (target: EventTarget | null): boolean => {
  if (typeof HTMLElement === 'undefined' || !(target instanceof HTMLElement)) return false;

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
  /** What the two fingers on the map do, once told (`twoFingerGesture`) */
  private gesture: 'tilt' | 'pinch' | undefined;
  private moved = false;
  /** The canvas's place on the page, read once: reading it on every pointer move would force a layout each time.
   * Read again after a resize, a scroll, and when a pointer comes in or goes down */
  private rect: DOMRect | undefined;
  /** The gestures on and their speeds (`Gestures`) */
  gestures: Required<Gestures>;
  /** Shift held: the street-level flight four times as fast */
  private shift = false;

  constructor(
    private readonly map: GeoMap,
    gestures: Gestures = {},
  ) {
    this.gestures = { ...DEFAULT_GESTURES, ...gestures };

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
      if (this.gestures.doubleClickZoom && !this.map.getFirstPerson())
        this.map.engine.zoomBy(e.shiftKey ? -1 : 1, ...this.local(e));
    });
    listen('contextmenu', (e) => e.preventDefault());

    // On the container: the keys work with the focus on a marker or a control too; the flight's keys held until
    // released, or until the map loses the focus
    const key = (e: KeyboardEvent) => this.onKey(e);
    const release = (e: KeyboardEvent) => {
      this.shift = e.shiftKey;
      this.map.engine.flyKey(e.code, false, this.flySpeed());
    };
    const blur = () => {
      this.shift = false;
      this.map.engine.stopFlying();
    };

    container.addEventListener('keydown', key);
    container.addEventListener('keyup', release);
    container.addEventListener('focusout', blur);
    this.cleanup.push(() => {
      container.removeEventListener('keydown', key);
      container.removeEventListener('keyup', release);
      container.removeEventListener('focusout', blur);
    });
  }

  /** Turns gestures on or off, changes their speeds: the ones given, the others kept */
  setGestures(gestures: Gestures): void {
    this.gestures = { ...this.gestures, ...gestures };
    if (!this.gestures.keyboard) this.map.engine.stopFlying();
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
    const touches = e.pointerType === 'touch' ? [...this.pointers.values()].length + 1 : 1;
    const { dragPan, dragRotate, touch } = this.gestures;

    // A gesture turned off: the pointer left to the page (a second finger, a turn, a pan)
    if ((touches > 1 && !touch) || (rotate && !dragRotate) || (!rotate && touches === 1 && !dragPan)) return;
    this.pointers.set(e.pointerId, { point, start: point, button: e.button, rotate, moved: [0, 0] });
    // A new gesture: told again from here
    this.gesture = undefined;
    this.pointers.forEach((q) => {
      q.moved = [0, 0];
    });
    // A turn goes around what the pointer grabbed (a roof, a mesh, the relief); a pinch around the center
    if (rotate && this.gestures.rotateAroundPointer && this.pointers.size === 1 && !this.map.getFirstPerson()) {
      this.map.engine.setPivot(...point);
    } else {
      this.map.engine.clearPivot();
    }
    this.moved = false;
    // Grabbing the map stops what moves it by itself (inertia, wheel zoom) and any running animation
    this.map.engine.grab();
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

    const eye = this.map.getFirstPerson();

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
      engine.rotate(0, (-dy / 2) * TOUCH_PITCH_RATE * this.gestures.rotateSpeed);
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
      const rate = ROTATE_RATE * this.gestures.rotateSpeed;

      engine.rotate(-dx * rate, -dy * rate);
    } else {
      engine.drag(p.point[0], p.point[1], point[0], point[1]);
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
    if (!p.rotate && this.pointers.size === 0 && !this.map.getFirstPerson() && this.gestures.inertia) {
      this.map.engine.release(...p.point);
    }
  }

  private onWheel(e: WheelEvent): void {
    // Off: the page scrolls over the map
    if (!this.gestures.scrollZoom) return;
    e.preventDefault();

    // Lines (Firefox mouse wheels) are about 33 px
    const pixels = e.deltaMode === 1 ? e.deltaY * 33 : e.deltaY;
    const eye = this.map.getFirstPerson();

    if (eye) {
      // At street level: a narrower or wider field of view
      this.map.setFirstPerson({ ...eye, fov: eye.fov * Math.exp(pixels * 0.001) });

      return;
    }
    // A trackpad's small steps follow the fingers, a mouse's notches ease (the engine's controls)
    this.map.engine.wheel(pixels, e.deltaMode === 0, ...this.local(e), this.gestures.zoomSpeed);
  }

  private onKey(e: KeyboardEvent): void {
    this.shift = e.shiftKey;
    if (!this.gestures.keyboard || e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || editable(e.target)) {
      return;
    }

    // At street level, the flight's keys move the eye while held; every key tells the flight's speed, Shift's own press
    // and release included (held mid-flight, Shift speeds it up at once)
    if (this.map.engine.flyKey(e.code, true, this.flySpeed())) {
      e.preventDefault();

      return;
    }

    const reduced = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

    // The camera eased where the key asks, the street-level eye turned by the arrows (the engine's controls)
    if (this.map.engine.key(e.key, e.shiftKey, reduced)) e.preventDefault();
  }

  /** How fast the street-level eye flies (`Gestures.flySpeed`), four times with Shift */
  private flySpeed(): number {
    return this.gestures.flySpeed * (this.shift ? 4 : 1);
  }
}
