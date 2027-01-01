/**
 * The clipping volume's handles over the map (`GeoMap.setClipVolume`, `handles`): an outline of its edges and discs to
 * size it (on a box's faces, a cylinder's rim, a polygon's vertices, its top and bottom) and one at its middle to move
 * it, placed after every frame. The engine reads the volume, says where they stand and what a drag of one changes
 * (`isard_analysis::visibility::clip::handles`); here they are drawn and the pointer followed.
 */

import type { Engine } from '../generated/wasm/isard_webgpu.js';
import type { Positioned } from '../map/overlay-host.ts';
import type { ClipVolume, LonLat, Point } from '../types.ts';

const SVG = 'http://www.w3.org/2000/svg';

/** What the handles need from the map */
export interface ClipVolumeHost {
  /** The map's engine of the moment */
  engine(): Engine;
  unproject(point: Point): LonLat | undefined;
  getCanvas(): HTMLCanvasElement;
  /** The volume changed by a handle: set, and told */
  moved(volume: ClipVolume): void;
}

/** The handles of a volume, over the map */
export class ClipVolumeHandles implements Positioned {
  /** Over the canvas, its drawing within */
  readonly element: HTMLDivElement;
  private readonly svg: SVGSVGElement;
  private lines: SVGLineElement[] = [];
  /** The handles drawn, in the engine's order */
  private discs: SVGCircleElement[] = [];
  /** The handle held (its disc, its number), the pointer and the volume where it was pressed, the ground grabbed */
  private held:
    | { index: number; disc: SVGCircleElement; start: Point; volume: ClipVolume; grab: LonLat | undefined }
    | undefined;

  constructor(
    private readonly host: ClipVolumeHost,
    private volume: ClipVolume,
  ) {
    this.svg = document.createElementNS(SVG, 'svg');
    this.element = document.createElement('div');
    this.element.className = 'isard-clipvolume';
    this.element.append(this.svg);
  }

  /** The volume the handles follow from the next placing (`position`, after each frame) */
  set(volume: ClipVolume): void {
    this.volume = volume;
  }

  position(): void {
    // How many edges, four numbers each, then three a handle; not a number out of sight
    // (none from the stand-in of an engine lost)
    const places = this.host.engine().clipVolumeHandles(this.volume) ?? new Float64Array(1);
    const [edges = 0] = places;
    const discsAt = 1 + 4 * edges;

    this.lines = this.resized(this.lines, edges, () => document.createElementNS(SVG, 'line'), true);
    this.discs = this.resized(this.discs, (places.length - discsAt) / 3, () => this.disc(), false);
    this.lines.forEach((line, i) => {
      const ends = places.subarray(1 + 4 * i, 5 + 4 * i);

      if (!shown(line, ends)) return;
      ['x1', 'y1', 'x2', 'y2'].forEach((name, k) => {
        line.setAttribute(name, String(ends[k]));
      });
    });
    this.discs.forEach((disc, i) => {
      const [x = Number.NaN, y = Number.NaN, moves = 0] = places.subarray(discsAt + 3 * i, discsAt + 3 * i + 3);

      disc.setAttribute('r', moves ? '8' : '6');
      disc.setAttribute('class', moves ? 'isard-clipvolume-move' : 'isard-clipvolume-size');
      if (!shown(disc, [x, y])) return;
      disc.setAttribute('cx', String(x));
      disc.setAttribute('cy', String(y));
    });
  }

  /** `elements` grown or cut to `count`, those made put `under` the others (the lines under the discs) or over them */
  private resized<T extends SVGElement>(elements: T[], count: number, make: () => T, under: boolean): T[] {
    elements.slice(count).forEach((e) => {
      e.remove();
    });

    const kept = elements.slice(0, count);
    const made = Array.from({ length: count - kept.length }, make);

    made.forEach((e) => {
      if (under) this.svg.prepend(e);
      else this.svg.append(e);
    });

    return [...kept, ...made];
  }

  private disc(): SVGCircleElement {
    const disc = document.createElementNS(SVG, 'circle');

    disc.addEventListener('pointerdown', (e) => this.down(e, disc));
    disc.addEventListener('pointermove', (e) => this.move(e));
    disc.addEventListener('pointerup', (e) => this.up(e));
    disc.addEventListener('pointercancel', (e) => this.up(e));
    // Safari may let the capture go: the release would then reach the map, not the disc
    disc.addEventListener('lostpointercapture', (e) => this.up(e));

    return disc;
  }

  private local(e: PointerEvent): Point {
    const rect = this.host.getCanvas().getBoundingClientRect();

    return [e.clientX - rect.left, e.clientY - rect.top];
  }

  private down(e: PointerEvent, disc: SVGCircleElement): void {
    if (e.button !== 0) return;

    const start = this.local(e);

    // The map must not pan under the handle
    e.stopPropagation();
    e.preventDefault();
    disc.setPointerCapture(e.pointerId);
    // The spot of the ground grabbed, kept under the pointer as the volume moves
    const grab = this.host.unproject(start);

    this.held = { index: this.discs.indexOf(disc), disc, start, volume: this.volume, grab };
  }

  private move(e: PointerEvent): void {
    if (!this.held) return;
    // No button held any more: its release was missed (the capture lost), the drag is over
    if (e.buttons === 0) {
      this.up(e);

      return;
    }
    e.stopPropagation();

    const { index, start, volume, grab = [Number.NaN, Number.NaN] } = this.held;
    const drag = Float64Array.of(...start, ...this.local(e), ...grab);
    const changed = this.host.engine().dragClipVolume(volume, index, drag);

    // The fields changed are those of the volume's own shape
    if (changed) this.host.moved(Object.assign({ ...volume }, changed));
  }

  private up(e: PointerEvent): void {
    if (!this.held) return;
    e.stopPropagation();
    if (this.held.disc.hasPointerCapture(e.pointerId)) this.held.disc.releasePointerCapture(e.pointerId);
    this.held = undefined;
  }
}

/** Shows `element` where its places are numbers, else hides it; whether it shows */
const shown = (element: SVGElement, places: ArrayLike<number>): boolean => {
  const visible = !Number.isNaN(places[0]);

  element.style.display = visible ? '' : 'none';

  return visible;
};
