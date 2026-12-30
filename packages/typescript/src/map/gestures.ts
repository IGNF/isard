/**
 * Mouse, touch and keyboard controls: the DOM's events read here, handed over as they come (pixels, lines, keys, the
 * fingers' moves) to the engine's controls (`isard_map::navigation::controls`), which hold the rates and say what each
 * gesture does. Every gesture only updates the camera and asks for a frame: the engine draws at most once per display
 * refresh, whatever the event rate of the device.
 */

import type { GeoMap } from '../map.ts';
import type { Filled, Gestures, Point } from '../types.ts';
import { defined } from '../util/defined.ts';

/** A press that moves less than this (CSS pixels) is a click */
const CLICK_TOLERANCE = 4;
/** Every gesture on, at its speed (`Gestures`) */
export const DEFAULT_GESTURES: Filled<Gestures> = {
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
export const NO_GESTURES: Partial<Filled<Gestures>> = {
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

export class Interaction {
  private readonly pointers = new Map<number, Pointer>();
  private readonly cleanup: (() => void)[] = [];
  private moved = false;
  /** The canvas's place on the page, read once: reading it on every pointer move would force a layout each time.
   * Read again after a resize, a scroll, and when a pointer comes in or goes down */
  private rect: DOMRect | undefined;
  /** The gestures on and their speeds (`Gestures`) */
  gestures: Filled<Gestures>;

  constructor(
    private readonly map: GeoMap,
    gestures: Gestures = {},
  ) {
    this.gestures = { ...DEFAULT_GESTURES, ...defined(gestures) };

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
      if (this.gestures.doubleClickZoom) this.map.engine.zoomBy(e.shiftKey ? -1 : 1, ...this.local(e));
    });
    listen('contextmenu', (e) => e.preventDefault());

    // On the container: the keys work with the focus on a marker or a control too; the flight's keys held until
    // released, or until the map loses the focus
    const key = (e: KeyboardEvent) => this.onKey(e);
    const release = (e: KeyboardEvent) => {
      this.map.engine.flyKey(e.code, false, e.shiftKey, this.gestures.flySpeed);
    };
    const blur = () => this.map.engine.stopFlying();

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
    this.gestures = { ...this.gestures, ...defined(gestures) };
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

  /** Whether one pointer dragged turns the map (`rotate`), or pans it */
  private drags(rotate: boolean): boolean {
    return rotate ? this.gestures.dragRotate : this.gestures.dragPan;
  }

  private down(e: PointerEvent): void {
    this.map.canvas.setPointerCapture(e.pointerId);

    const point = this.local(e);
    const rotate = e.button === 2 || e.ctrlKey || e.shiftKey;
    const touches = e.pointerType === 'touch' ? this.pointers.size + 1 : 1;

    // Two fingers' gestures turned off: the second left to the page
    if (touches > 1 && !this.gestures.touch) return;
    this.pointers.set(e.pointerId, { point, start: point, button: e.button, rotate, moved: [0, 0] });
    // Its gesture turned off: the map not held, the pointer followed for its click alone
    if (touches === 1 && !this.drags(rotate)) {
      this.moved = false;

      return;
    }
    // A new gesture: told again from here (the engine's `grab` below)
    this.pointers.forEach((q) => {
      q.moved = [0, 0];
    });
    // A turn goes around what the pointer grabbed (a roof, a mesh, the relief); a pinch around the center
    if (rotate && this.gestures.rotateAroundPointer && this.pointers.size === 1 && !this.map.getFirstPerson()) {
      this.map.engine.setPivot(...point);
    } else {
      this.map.engine.clearPivot();
    }
    // A gesture of several fingers is no click
    this.moved = this.pointers.size > 1;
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

    const engine = this.map.engine;
    const other = [...this.pointers.values()].find((q) => q !== p);

    p.moved = [p.moved[0] + dx, p.moved[1] + dy];
    // Two fingers: a tilt or a pinch, once told; a turn; a pan (at street level, each turns the eye)
    if (this.pointers.size === 2 && other) {
      engine.twoFingers(...p.point, ...point, ...other.point, ...p.moved, ...other.moved, this.gestures.rotateSpeed);
    } else if (!this.drags(p.rotate)) {
      p.point = point;

      return;
    } else if (p.rotate) {
      engine.turn(dx, dy, this.gestures.rotateSpeed);
    } else {
      // Three fingers or more: each brings its share, the map following their mean, as MapLibre's
      const fingers = this.pointers.size;

      engine.drag(...p.point, p.point[0] + dx / fingers, p.point[1] + dy / fingers);
    }
    p.point = point;
    this.map.requestRender();
  }

  private up(e: PointerEvent): void {
    const p = this.pointers.get(e.pointerId);

    if (!p) return;
    this.pointers.delete(e.pointerId);
    if (p.rotate) this.map.engine.clearPivot();
    // The next frame sends 'moveend' if the camera stays
    this.map.requestRender();
    if (!this.moved && e.type === 'pointerup' && p.button === 0 && this.pointers.size === 0) {
      this.map.emit('click', { point: p.point, lonLat: this.map.unproject(p.point) });

      return;
    }
    if (
      !p.rotate &&
      this.drags(false) &&
      this.pointers.size === 0 &&
      !this.map.getFirstPerson() &&
      this.gestures.inertia
    ) {
      this.map.engine.release(...p.point);
    }
  }

  private onWheel(e: WheelEvent): void {
    // Off: the page scrolls over the map
    if (!this.gestures.scrollZoom) return;
    e.preventDefault();

    // A trackpad's small steps follow the fingers, a mouse's notches ease, at street level the field of view changes
    // (the engine's controls, which also turn lines into pixels)
    this.map.engine.wheel(e.deltaY, e.deltaMode, ...this.local(e), this.gestures.zoomSpeed);
  }

  private onKey(e: KeyboardEvent): void {
    if (!this.gestures.keyboard || e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || editable(e.target)) {
      return;
    }

    // At street level, the flight's keys move the eye while held; every key tells the flight's speed, Shift's own press
    // and release included (held mid-flight, Shift speeds it up at once)
    if (this.map.engine.flyKey(e.code, true, e.shiftKey, this.gestures.flySpeed)) {
      e.preventDefault();

      return;
    }

    const reduced = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

    // The camera eased where the key asks, the street-level eye turned by the arrows (the engine's controls)
    if (this.map.engine.key(e.key, e.shiftKey, reduced)) e.preventDefault();
  }
}
