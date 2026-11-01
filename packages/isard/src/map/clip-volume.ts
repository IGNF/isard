/**
 * The clipping volume (`GeoMap.setClipVolume`): given to the engine, and its handles over the map, an outline of its
 * edges and discs to size it (on a box's faces, a cylinder's rim, a polygon's vertices, its top and bottom) and one at
 * its middle to move it, placed after every frame.
 */

import { rgb } from '../settings.ts';
import type { ClipVolume, LonLat, Point } from '../types.ts';
import type { Positioned } from '../ui/overlay.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** The faces' color by default: plaster, as a section on a plan */
const SECTION = '#d9cfc1';
/** Metres a side, a radius or a height keeps at least */
const SMALLEST = 0.2;
/** The vertices a polygon keeps at most (the engine's) */
const POLYGON = 16;
/** Segments of a cylinder's outline */
const ROUND = 48;
const SVG = 'http://www.w3.org/2000/svg';
const SHAPES = { box: 0, cylinder: 1, polygon: 2 } as const;

/** Metres east, north and up of a volume's foot's center */
type Local = [east: number, north: number, up: number];

/** A volume's foot's center: a box's or a cylinder's position, a polygon's vertices' mean */
const originOf = (volume: ClipVolume): LonLat => {
  if (volume.shape !== 'polygon') return volume.position;

  const n = Math.max(1, volume.polygon.length);
  const [lon, lat] = volume.polygon.reduce(([a, b], [x, y]) => [a + x, b + y], [0, 0]);

  return [lon / n, lat / n];
};

/** Metres east and north of `origin` to degrees, and back, on a body of `radius` metres */
const metric = (origin: LonLat, radius: number) => {
  const degrees = 180 / Math.PI;
  const across = radius * Math.cos(origin[1] / degrees);

  return {
    lonLat: (east: number, north: number): LonLat => [
      origin[0] + (east / across) * degrees,
      origin[1] + (north / radius) * degrees,
    ],
    local: ([lon, lat]: LonLat): [number, number] => [
      ((lon - origin[0]) / degrees) * across,
      ((lat - origin[1]) / degrees) * radius,
    ],
  };
};

/** A volume's metres across and along (a cylinder's diameter) and its heading, for the engine */
const footprintOf = (volume: ClipVolume): [number, number, number] => {
  if (volume.shape === 'box') return [volume.width, volume.length, volume.heading ?? 0];
  if (volume.shape === 'cylinder') return [volume.radius * 2, volume.radius * 2, 0];

  return [0, 0, 0];
};

/** Sets the volume in the engine, or clears it without one; `radius` the body's (metres to degrees) */
export const applyClipVolume = (engine: Engine, volume: ClipVolume | undefined, radius: number): void => {
  if (!volume) {
    engine.clearClipVolume();

    return;
  }

  const origin = originOf(volume);
  const { local } = metric(origin, radius);
  const section = volume.sectionColor === null ? [] : rgb(volume.sectionColor ?? SECTION);
  const [width, length, heading] = footprintOf(volume);
  const polygon = volume.shape === 'polygon' ? volume.polygon.slice(0, POLYGON).flatMap((v) => local(v)) : [];

  engine.setClipVolume(
    new Float64Array([
      origin[0],
      origin[1],
      volume.altitude ?? 0,
      width,
      length,
      volume.height,
      heading,
      volume.cut === 'outside' ? 0 : 1,
      volume.altitudeReference === 'sea' ? 0 : 1,
      SHAPES[volume.shape],
    ]),
    new Float64Array(polygon),
    new Float32Array(section),
  );
};

/** What the handles need from the map */
export interface ClipVolumeHost {
  project(lonLat: LonLat, height?: number): Point | undefined;
  unproject(point: Point): LonLat | undefined;
  elevationAt(lonLat: LonLat): number | undefined;
  getCanvas(): HTMLCanvasElement;
  /** The volume changed by a handle: set, and told */
  moved(volume: ClipVolume): void;
}

/**
 * A handle: where it stands, and how a drag changes the volume. `along`: dragged along a direction (metres east, north
 * and up a metre), the volume changed by the metres dragged that way; `ground`: dragged on the ground, the volume
 * changed by the metres east and north the ground under the pointer moved
 */
type Handle = { at: Local; move?: true } & (
  | { along: Local; resize: (volume: ClipVolume, metres: number) => ClipVolume }
  | { ground: (volume: ClipVolume, east: number, north: number) => ClipVolume }
);

/** The volume's foot and top moved: `top` the top face, else the bottom one, `metres` outward */
const heightened = (volume: ClipVolume, top: boolean, metres: number): ClipVolume => {
  const height = Math.max(SMALLEST, volume.height + metres);

  return top
    ? { ...volume, height }
    : { ...volume, height, altitude: (volume.altitude ?? 0) - (height - volume.height) };
};

/** The volume moved `east` and `north` metres */
const moved = (volume: ClipVolume, east: number, north: number, radius: number): ClipVolume => {
  if (volume.shape === 'polygon') {
    return {
      ...volume,
      polygon: volume.polygon.map((v) => {
        const { local, lonLat } = metric(v, radius);
        const [e, n] = local(v);

        return lonLat(e + east, n + north);
      }),
    };
  }

  return { ...volume, position: metric(volume.position, radius).lonLat(east, north) };
};

/** The handles of a volume, over the map */
export class ClipVolumeHandles implements Positioned {
  /** Over the canvas, its drawing within */
  readonly element: HTMLDivElement;
  private readonly svg: SVGSVGElement;
  private lines: SVGLineElement[] = [];
  private discs: SVGCircleElement[] = [];
  /** The handles drawn, as the discs are */
  private handles: Handle[] = [];
  /** The handle held (its disc), the pointer and the volume where it was pressed, the ground grabbed */
  private held:
    | { handle: Handle; disc: SVGCircleElement; start: Point; volume: ClipVolume; grab: LonLat | undefined }
    | undefined;

  constructor(
    private readonly host: ClipVolumeHost,
    private volume: ClipVolume,
    /** Metres of the body's radius (metres to degrees) */
    private readonly radius: number,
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
    const segments = this.outline(this.volume);

    this.handles = this.handlesOf(this.volume);
    this.lines = this.resized(this.lines, segments.length, () => document.createElementNS(SVG, 'line'), true);
    this.discs = this.resized(this.discs, this.handles.length, () => this.disc(), false);
    segments.forEach(([a, b], i) => {
      const [p, q] = [this.screen(a), this.screen(b)];
      const line = this.lines[i];

      if (!line) return;
      line.style.display = p && q ? '' : 'none';
      if (!p || !q) return;
      line.setAttribute('x1', String(p[0]));
      line.setAttribute('y1', String(p[1]));
      line.setAttribute('x2', String(q[0]));
      line.setAttribute('y2', String(q[1]));
    });
    this.handles.forEach((handle, i) => {
      const p = this.screen(handle.at);
      const disc = this.discs[i];

      if (!disc) return;
      disc.setAttribute('r', handle.move ? '8' : '6');
      disc.setAttribute('class', handle.move ? 'isard-clipvolume-move' : 'isard-clipvolume-size');
      disc.style.display = p ? '' : 'none';
      if (!p) return;
      disc.setAttribute('cx', String(p[0]));
      disc.setAttribute('cy', String(p[1]));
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

  /** A point of the volume on the screen */
  private screen([east, north, up]: Local, volume = this.volume): Point | undefined {
    const origin = originOf(volume);
    const lonLat = metric(origin, this.radius).lonLat(east, north);
    // `project` measures from the relief: an altitude above the ellipsoid less the relief under the volume
    const ground = volume.altitudeReference === 'sea' ? (this.host.elevationAt(origin) ?? 0) : 0;

    return this.host.project(lonLat, (volume.altitude ?? 0) - ground + up);
  }

  /** The volume's foot outline (metres east and north of its center), closed by its first point */
  private foot(volume: ClipVolume): [number, number][] {
    if (volume.shape === 'cylinder') {
      return Array.from({ length: ROUND }, (_, k) => {
        const a = (2 * Math.PI * k) / ROUND;

        return [volume.radius * Math.cos(a), volume.radius * Math.sin(a)];
      });
    }
    if (volume.shape === 'polygon') {
      const { local } = metric(originOf(volume), this.radius);

      return volume.polygon.map((v) => local(v));
    }

    const heading = ((volume.heading ?? 0) * Math.PI) / 180;
    const [sin, cos] = [Math.sin(heading), Math.cos(heading)];
    const [w, l] = [volume.width / 2, volume.length / 2];

    return [
      [-w, -l],
      [w, -l],
      [w, l],
      [-w, l],
    ].map(([a, b]) => [(a ?? 0) * cos + (b ?? 0) * sin, (b ?? 0) * cos - (a ?? 0) * sin]);
  }

  /** The edges: the foot's and the top's outlines, and the uprights at their corners (four of a cylinder's) */
  private outline(volume: ClipVolume): [Local, Local][] {
    const foot = this.foot(volume);
    const h = volume.height;
    const ring = (up: number) =>
      foot.map(([e, n], k): [Local, Local] => {
        const [e2, n2] = foot[(k + 1) % foot.length] ?? [e, n];

        return [
          [e, n, up],
          [e2, n2, up],
        ];
      });
    const uprights = (volume.shape === 'cylinder' ? foot.filter((_, k) => k % (ROUND / 4) === 0) : foot).map(
      ([e, n]): [Local, Local] => [
        [e, n, 0],
        [e, n, h],
      ],
    );

    return [...ring(0), ...ring(h), ...uprights];
  }

  /** The handles of a volume: its sides', its top's and bottom's, the one that moves it */
  private handlesOf(volume: ClipVolume): Handle[] {
    const h = volume.height;
    const vertical: Handle[] = [
      { at: [0, 0, h], along: [0, 0, 1], resize: (v, m) => heightened(v, true, m) },
      { at: [0, 0, 0], along: [0, 0, -1], resize: (v, m) => heightened(v, false, m) },
    ];
    const move: Handle = {
      at: [0, 0, h / 2],
      move: true,
      ground: (v, east, north) => moved(v, east, north, this.radius),
    };

    return [...this.sides(volume), ...vertical, move];
  }

  /** The handles on a volume's sides: a box's four faces, a cylinder's rim, a polygon's vertices */
  private sides(volume: ClipVolume): Handle[] {
    const h = volume.height / 2;

    if (volume.shape === 'cylinder') {
      return [
        {
          at: [volume.radius, 0, h],
          along: [1, 0, 0],
          resize: (v, m) => (v.shape === 'cylinder' ? { ...v, radius: Math.max(SMALLEST, v.radius + m) } : v),
        },
      ];
    }
    if (volume.shape === 'polygon') {
      const { local } = metric(originOf(volume), this.radius);
      const shifted = (vertex: LonLat, east: number, north: number) => metric(vertex, this.radius).lonLat(east, north);

      return volume.polygon.map((vertex, k) => {
        const [e, n] = local(vertex);

        return {
          at: [e, n, 0],
          ground: (v, east, north) =>
            v.shape === 'polygon'
              ? { ...v, polygon: v.polygon.map((p, i) => (i === k ? shifted(p, east, north) : p)) }
              : v,
        };
      });
    }

    const heading = ((volume.heading ?? 0) * Math.PI) / 180;
    const [sin, cos] = [Math.sin(heading), Math.cos(heading)];
    // Across and along its heading, east and north
    const across: [number, number] = [cos, -sin];
    const along: [number, number] = [sin, cos];
    const face = (axis: [number, number], half: number, side: -1 | 1, width: boolean): Handle => ({
      at: [axis[0] * half * side, axis[1] * half * side, h],
      along: [axis[0] * side, axis[1] * side, 0],
      resize: (v, m) => {
        if (v.shape !== 'box') return v;

        const size = Math.max(SMALLEST, (width ? v.width : v.length) + m);
        const shift = (side * (size - (width ? v.width : v.length))) / 2;
        const box = width ? { ...v, width: size } : { ...v, length: size };

        // The center half-way along the move, on the side of the face moved: the opposite face where it was
        return moved(box, axis[0] * shift, axis[1] * shift, this.radius);
      },
    });

    return [
      face(across, volume.width / 2, -1, true),
      face(across, volume.width / 2, 1, true),
      face(along, volume.length / 2, -1, false),
      face(along, volume.length / 2, 1, false),
    ];
  }

  private local(e: PointerEvent): Point {
    const rect = this.host.getCanvas().getBoundingClientRect();

    return [e.clientX - rect.left, e.clientY - rect.top];
  }

  private down(e: PointerEvent, disc: SVGCircleElement): void {
    const handle = this.handles[this.discs.indexOf(disc)];

    if (e.button !== 0 || !handle) return;

    const start = this.local(e);

    // The map must not pan under the handle
    e.stopPropagation();
    e.preventDefault();
    disc.setPointerCapture(e.pointerId);
    // The spot of the ground grabbed, kept under the pointer as the volume moves
    this.held = { handle, disc, start, volume: this.volume, grab: this.host.unproject(start) };
  }

  private move(e: PointerEvent): void {
    if (!this.held) return;
    // No button held any more: its release was missed (the capture lost), the drag is over
    if (e.buttons === 0) {
      this.up(e);

      return;
    }
    e.stopPropagation();

    const { handle, start, volume, grab } = this.held;
    const at = this.local(e);

    if ('ground' in handle) {
      const lonLat = this.host.unproject(at);

      if (!lonLat || !grab) return;

      // As far as the ground under the pointer moved from the spot grabbed
      const [east, north] = metric(grab, this.radius).local(lonLat);

      this.host.moved(handle.ground(volume, east, north));

      return;
    }

    const metres = this.dragged(volume, handle, [at[0] - start[0], at[1] - start[1]]);

    if (metres !== undefined) this.host.moved(handle.resize(volume, metres));
  }

  /** Metres the pointer dragged a handle along its direction: the drag along that direction on the screen */
  private dragged(volume: ClipVolume, handle: Handle & { along: Local }, [dx, dy]: Point): number | undefined {
    const [e, n, u] = handle.at;
    const [de, dn, du] = handle.along;
    const from = this.screen(handle.at, volume);
    // Where the handle goes a metre that way, on the screen: pixels per metre along it
    const to = this.screen([e + de, n + dn, u + du], volume);

    if (!from || !to) return undefined;

    const [ax, ay] = [to[0] - from[0], to[1] - from[1]];
    const squared = ax * ax + ay * ay;

    return squared > 1e-6 ? (dx * ax + dy * ay) / squared : undefined;
  }

  private up(e: PointerEvent): void {
    if (!this.held) return;
    e.stopPropagation();
    if (this.held.disc.hasPointerCapture(e.pointerId)) this.held.disc.releasePointerCapture(e.pointerId);
    this.held = undefined;
  }
}
