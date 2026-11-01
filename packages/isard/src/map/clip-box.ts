/**
 * The clipping box (`GeoMap.setClipBox`): given to the engine, and its handles over the map, an outline of its edges
 * and a disc on each face to size it, one at its middle to move it, placed after every frame.
 */

import { rgb } from '../settings.ts';
import type { ClipBox, LonLat, Point } from '../types.ts';
import type { Positioned } from '../ui/overlay.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** The faces' color by default: plaster, as a section on a plan */
const SECTION = '#d9cfc1';
/** Metres a side of the box keeps at least */
const SMALLEST = 0.2;
const SVG = 'http://www.w3.org/2000/svg';

/** Sets the box in the engine, or clears it without one */
export const applyClipBox = (engine: Engine, box: ClipBox | undefined): void => {
  if (!box) {
    engine.clearClipBox();

    return;
  }

  const [width, length, height] = box.size;
  const section = box.sectionColor === null ? [] : rgb(box.sectionColor ?? SECTION);

  engine.setClipBox(
    new Float64Array([
      box.position[0],
      box.position[1],
      box.altitude ?? 0,
      width,
      length,
      height,
      box.heading ?? 0,
      box.cut === 'outside' ? 0 : 1,
      box.altitudeReference === 'sea' ? 0 : 1,
    ]),
    new Float32Array(section),
  );
};

/** What the handles need from the map */
export interface ClipBoxHost {
  project(lonLat: LonLat, height?: number): Point | undefined;
  unproject(point: Point): LonLat | undefined;
  elevationAt(lonLat: LonLat): number | undefined;
  getCanvas(): HTMLCanvasElement;
  /** The box changed by a handle: set, and told */
  moved(box: ClipBox): void;
}

/** A face's handle: its axis (0 across, 1 along, 2 up) and side */
interface Face {
  axis: 0 | 1 | 2;
  side: -1 | 1;
}

/** A handle: on a face, or at the middle (moves the box, clear of the bottom face's) */
type Handle = Face | 'move';

/** Metres across, along and up from the foot's center of a face's center, `out` metres out of it */
const faceAt = (box: ClipBox, { axis, side }: Face, out = 0): [number, number, number] => {
  const [, , h] = box.size;
  const offset: [number, number, number] = [0, 0, h / 2];

  offset[axis] = axis === 2 ? (side > 0 ? h : 0) + side * out : side * (box.size[axis] / 2 + out);

  return offset;
};

/** The 12 edges of the box, as pairs of corners (bit 0 across, 1 along, 2 up) */
const EDGES: [number, number][] = [
  [0, 1],
  [2, 3],
  [4, 5],
  [6, 7],
  [0, 2],
  [1, 3],
  [4, 6],
  [5, 7],
  [0, 4],
  [1, 5],
  [2, 6],
  [3, 7],
];

const HANDLES: Handle[] = [
  { axis: 0, side: -1 },
  { axis: 0, side: 1 },
  { axis: 1, side: -1 },
  { axis: 1, side: 1 },
  { axis: 2, side: -1 },
  { axis: 2, side: 1 },
  'move',
];

/** The handles of a box, over the map */
export class ClipBoxHandles implements Positioned {
  /** Over the canvas, its drawing within */
  readonly element: HTMLDivElement;
  private readonly lines: SVGLineElement[];
  private readonly discs: SVGCircleElement[];
  /** The handle held (its disc), the pointer and the box where it was pressed */
  private held: { handle: Handle; disc: SVGCircleElement; start: Point; box: ClipBox; grab: Point } | undefined;

  constructor(
    private readonly host: ClipBoxHost,
    private box: ClipBox,
    /** Metres of the body's radius (metres to degrees) */
    private readonly radius: number,
  ) {
    const svg = document.createElementNS(SVG, 'svg');

    this.element = document.createElement('div');
    this.element.className = 'isard-clipbox';
    this.element.append(svg);
    this.lines = EDGES.map(() => svg.appendChild(document.createElementNS(SVG, 'line')));
    this.discs = HANDLES.map((handle) => {
      const disc = document.createElementNS(SVG, 'circle');

      disc.setAttribute('r', handle === 'move' ? '8' : '6');
      disc.setAttribute('class', handle === 'move' ? 'isard-clipbox-move' : 'isard-clipbox-face');
      disc.addEventListener('pointerdown', (e) => this.down(e, handle, disc));
      disc.addEventListener('pointermove', (e) => this.move(e));
      disc.addEventListener('pointerup', (e) => this.up(e));
      disc.addEventListener('pointercancel', (e) => this.up(e));
      // Safari may let the capture go: the release would then reach the map, not the disc
      disc.addEventListener('lostpointercapture', (e) => this.up(e));

      return svg.appendChild(disc);
    });
  }

  /** The box the handles follow from the next placing (`position`, after each frame) */
  set(box: ClipBox): void {
    this.box = box;
  }

  position(): void {
    const corners = this.corners(this.box);
    const centers = HANDLES.map((handle) => this.handleAt(this.box, handle));

    EDGES.forEach(([a, b], i) => {
      const [p, q] = [corners[a], corners[b]];
      const line = this.lines[i];

      if (!line) return;
      line.style.display = p && q ? '' : 'none';
      if (!p || !q) return;
      line.setAttribute('x1', String(p[0]));
      line.setAttribute('y1', String(p[1]));
      line.setAttribute('x2', String(q[0]));
      line.setAttribute('y2', String(q[1]));
    });
    centers.forEach((p, i) => {
      const disc = this.discs[i];

      if (!disc) return;
      disc.style.display = p ? '' : 'none';
      if (!p) return;
      disc.setAttribute('cx', String(p[0]));
      disc.setAttribute('cy', String(p[1]));
    });
  }

  /** A point of the box, metres across and along its heading from its foot's center and up from its foot */
  private at(box: ClipBox, across: number, along: number, up: number): Point | undefined {
    const heading = ((box.heading ?? 0) * Math.PI) / 180;
    const [sin, cos] = [Math.sin(heading), Math.cos(heading)];
    const lonLat = this.offset(box.position, across * cos + along * sin, along * cos - across * sin);
    // `project` measures from the relief: an altitude above the ellipsoid less the relief under the box
    const ground = box.altitudeReference === 'sea' ? (this.host.elevationAt(box.position) ?? 0) : 0;

    return this.host.project(lonLat, (box.altitude ?? 0) - ground + up);
  }

  private corners(box: ClipBox): (Point | undefined)[] {
    const [w, l, h] = box.size;

    return Array.from({ length: 8 }, (_, k) =>
      this.at(box, (k & 1 ? 0.5 : -0.5) * w, (k & 2 ? 0.5 : -0.5) * l, k & 4 ? h : 0),
    );
  }

  /** Where a handle stands on the screen: a face's center, or the box's */
  private handleAt(box: ClipBox, handle: Handle): Point | undefined {
    return handle === 'move' ? this.at(box, 0, 0, box.size[2] / 2) : this.at(box, ...faceAt(box, handle));
  }

  private local(e: PointerEvent): Point {
    const rect = this.host.getCanvas().getBoundingClientRect();

    return [e.clientX - rect.left, e.clientY - rect.top];
  }

  private down(e: PointerEvent, handle: Handle, disc: SVGCircleElement): void {
    if (e.button !== 0) return;

    const start = this.local(e);
    // The spot of the ground grabbed, kept under the pointer as the box moves
    const grab = handle === 'move' ? this.host.unproject(start) : undefined;

    // The map must not pan under the handle
    e.stopPropagation();
    e.preventDefault();
    disc.setPointerCapture(e.pointerId);
    this.held = {
      handle,
      disc,
      start,
      box: { ...this.box, size: [...this.box.size] },
      grab: grab ? [grab[0] - this.box.position[0], grab[1] - this.box.position[1]] : [0, 0],
    };
  }

  private move(e: PointerEvent): void {
    if (!this.held) return;
    // No button held any more: its release was missed (the capture lost), the drag is over
    if (e.buttons === 0) {
      this.up(e);

      return;
    }
    e.stopPropagation();

    const { handle, start, box, grab } = this.held;
    const at = this.local(e);

    if (handle === 'move') {
      // The ground under the pointer, the grabbed spot kept under it
      const lonLat = this.host.unproject(at);

      if (lonLat) this.host.moved({ ...box, position: [lonLat[0] - grab[0], lonLat[1] - grab[1]] });

      return;
    }

    const metres = this.dragged(box, handle, [at[0] - start[0], at[1] - start[1]]);

    if (metres !== undefined) this.host.moved(this.resized(box, handle, metres));
  }

  /** Metres the pointer dragged a face outward: the drag along the face's axis on the screen */
  private dragged(box: ClipBox, face: Face, [dx, dy]: Point): number | undefined {
    const from = this.at(box, ...faceAt(box, face));
    // Where the face's center goes a metre out, on the screen: pixels per metre along its axis
    const to = this.at(box, ...faceAt(box, face, 1));

    if (!from || !to) return undefined;

    const [ax, ay] = [to[0] - from[0], to[1] - from[1]];
    const squared = ax * ax + ay * ay;

    return squared > 1e-6 ? (dx * ax + dy * ay) / squared : undefined;
  }

  /** The box with a face moved `metres` outward, the opposite face where it was */
  private resized(box: ClipBox, { axis, side }: Face, metres: number): ClipBox {
    const size: [number, number, number] = [...box.size];
    const grown = Math.max(SMALLEST, size[axis] + metres);
    const moved = grown - size[axis];

    size[axis] = grown;
    if (axis === 2) {
      // The foot lowered when the bottom face goes down
      return side > 0 ? { ...box, size } : { ...box, size, altitude: (box.altitude ?? 0) - moved };
    }

    // The center half-way along the move, on the side of the face moved
    const heading = ((box.heading ?? 0) * Math.PI) / 180;
    const [sin, cos] = [Math.sin(heading), Math.cos(heading)];
    const shift = (side * moved) / 2;
    const [east, north] = axis === 0 ? [shift * cos, -shift * sin] : [shift * sin, shift * cos];
    return { ...box, size, position: this.offset(box.position, east, north) };
  }

  /** A position `east` and `north` metres from another */
  private offset([lon, lat]: LonLat, east: number, north: number): LonLat {
    return [
      lon + (east / (this.radius * Math.cos((lat * Math.PI) / 180))) * (180 / Math.PI),
      lat + (north / this.radius) * (180 / Math.PI),
    ];
  }

  private up(e: PointerEvent): void {
    if (!this.held) return;
    e.stopPropagation();
    if (this.held.disc.hasPointerCapture(e.pointerId)) this.held.disc.releasePointerCapture(e.pointerId);
    this.held = undefined;
  }
}
