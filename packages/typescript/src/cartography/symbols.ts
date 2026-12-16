/**
 * Text labels and icons from GeoJSON: at points, at the middle of lines, at the center of polygons. Shaped on the page,
 * placed by the engine every frame with collisions shared by all symbol layers (the top layer first, each layer in
 * data order), drawn with a halo, standing on the relief. The icons are the map's images (`map.addImage`, a vector
 * basemap's sprite), beside their text or stretched around it.
 */

import {
  type Feature,
  type FeatureData,
  featuresOf,
  type Geometry,
  type Position,
  type Properties,
  parseColor,
  type Size,
} from '../data/features.ts';
import { Layer } from '../layers/layers.ts';
import { evaluate, passes, stops } from '../style/feature-values.ts';
import type { Overlap } from '../types.api.ts';
import type { LayerHost } from '../types.ts';
import { toMercator } from '../util/geo.ts';
import { clamp } from '../util/math.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { codes, DEFAULT_FONT, type Glyph, type Glyphs, type Shaping, shape, type TextPart } from './glyphs.ts';
import { type Icons, layoutIcon } from './icons.ts';
import type { SymbolStyle } from './symbols.api.ts';

/** Where a geometry is labelled: its points, the middle of its longest line (with the direction of the line there,
 * and the line with that middle as one of its points, for a text that follows it), the centroid of its largest
 * polygon */
const anchors = (
  geometry: Geometry | null,
): { at: Position; along?: [number, number]; path?: Position[]; pathAnchor?: number }[] => {
  if (geometry?.type === 'LineString' || geometry?.type === 'MultiLineString') {
    const lines = geometry.type === 'LineString' ? [geometry.coordinates] : geometry.coordinates;
    const middle = lineMiddle(lines);

    return middle ? [middle] : [];
  }

  return points(geometry).map((p) => ({ at: p }));
};

/** The middle of the longest of lines, measured in Mercator as the map draws them: the point, the direction of its
 * segment (lon, lat), and the line with the point put in it */
const lineMiddle = (
  lines: Position[][],
): { at: Position; along: [number, number]; path: Position[]; pathAnchor: number } | undefined => {
  const lengths = lines.map((l) => {
    const m = l.map((p) => toMercator(p));

    return m.slice(1).map((p, i) => Math.hypot(p[0] - (m[i]?.[0] ?? 0), p[1] - (m[i]?.[1] ?? 0)));
  });
  const totals = lengths.map((d) => d.reduce((a, b) => a + b, 0));
  const best = totals.reduce((b, t, i) => (t > (totals[b] ?? 0) ? i : b), 0);
  const line = lines[best] ?? [];
  const segments = lengths[best] ?? [];
  let rest = (totals[best] ?? 0) / 2;

  for (let i = 1; i < line.length; i += 1) {
    const [a, b] = [line[i - 1], line[i]];
    const d = segments[i - 1] ?? 0;

    if (!a || !b) continue;
    if (d >= rest && d > 0) {
      const t = rest / d;
      const at: Position = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];

      return {
        at,
        along: [b[0] - a[0], b[1] - a[1]],
        path: [...line.slice(0, i), at, ...line.slice(i)],
        pathAnchor: i,
      };
    }
    rest -= d;
  }

  const first = line[0];

  return first ? { at: first, along: [0, 0], path: [], pathAnchor: 0 } : undefined;
};

/** The icon of a label as packed: its scale, box, color, quads and flags */
interface LaidIcon {
  iconScale: Size;
  iconBox: [number, number, number, number];
  iconColor: [number, number, number, number];
  quads: number[][];
  iconTurns: boolean;
  fitted: boolean;
  iconFlags: number;
}

/** The anchors of points, polygons and the lines of a collection (a line's own: `lineMiddle`) */
const points = (geometry: Geometry | null): Position[] => {
  if (!geometry) return [];
  switch (geometry.type) {
    case 'Point':
      return [geometry.coordinates];
    case 'MultiPoint':
      return geometry.coordinates;
    case 'LineString':
    case 'MultiLineString': {
      // In a collection: the middle alone
      const at = lineMiddle(geometry.type === 'LineString' ? [geometry.coordinates] : geometry.coordinates)?.at;

      return at ? [at] : [];
    }
    case 'Polygon':
    case 'MultiPolygon': {
      const polygons = geometry.type === 'Polygon' ? [geometry.coordinates] : geometry.coordinates;
      let best: Position | undefined;
      let bestArea = 0;

      for (const p of polygons) {
        const ring = p[0] ?? [];
        let [a, cx, cy] = [0, 0, 0];

        for (let i = 0; i + 1 < ring.length; i += 1) {
          const [x0, y0] = ring[i] ?? [0, 0];
          const [x1, y1] = ring[i + 1] ?? [0, 0];
          const cross = x0 * y1 - x1 * y0;

          a += cross;
          cx += (x0 + x1) * cross;
          cy += (y0 + y1) * cross;
        }
        if (Math.abs(a) > bestArea) {
          bestArea = Math.abs(a);
          best = [cx / (3 * a), cy / (3 * a)];
        }
      }

      return best ? [best] : [];
    }
    case 'GeometryCollection':
      return geometry.geometries.flatMap(points);
  }
};

/** The map's glyphs and icons, for a layer */
export interface GlyphHost extends LayerHost {
  readonly glyphs: Glyphs;
  readonly icons: Icons;
}

/** Flags of a label for the engine (`flag` in symbols.rs) */
const FLAG = {
  textCurved: 2048,
  textOverlap: 1,
  textIgnore: 2,
  iconOverlap: 4,
  iconIgnore: 8,
  textOptional: 16,
  iconOptional: 32,
  text: 64,
  icon: 128,
  textAlong: 256,
  iconAlong: 512,
  iconUpright: 1024,
} as const;

/** Flags of an overlap: allowed to overlap, ignored by the placement */
const overlapFlags = (overlap: Overlap, allow: number, ignore: number): number => {
  if (overlap === true) return allow | ignore;
  if (overlap === 'allow') return allow;

  return overlap === 'ignore' ? ignore : 0;
};

/** Room around an icon's box, CSS pixels (MapLibre's default `icon-padding`) */
const ICON_PADDING = 2;

/** Labels built for the engine: an anchor (Mercator x, y), a collision box, a style per label; glyph quads whose first
 * number is their label's index */
export interface Labels {
  anchors: Float64Array;
  boxes: Float32Array;
  styles: Float32Array;
  quads: Float32Array;
  /** For each label: its line's number of points, its anchor's index among them, then the points (Mercator); 0, 0
   * for a label whose text does not follow its line */
  paths: Float64Array;
}

/** Numbers per quad: its label's index, its place, its atlas coordinates, its scale (a glyph's; -1 or -2: an icon),
 * its turn */
const QUAD = 11;

/** Labels of the features `from` to `to` (excluded) of a list */
interface Piece extends Labels {
  count: number;
}

/** The main thread's time a shaping takes before it lets a frame be drawn (ms): thousands of features are shaped over
 * several frames instead of holding one */
const SLICE_MS = 6;
/** Features shaped between two looks at the time */
const SLICE_FEATURES = 128;

/** Lets the browser draw a frame and handle the events waiting */
const pause = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));

/** The labels of pieces one after the other, the quads' label indices moved past those of the pieces before */
const concat = (pieces: readonly Piece[]): Labels => {
  if (pieces.length === 1 && pieces[0]) return pieces[0];

  const length = (key: keyof Labels) => pieces.reduce((n, c) => n + c[key].length, 0);
  const out: Labels = {
    anchors: new Float64Array(length('anchors')),
    boxes: new Float32Array(length('boxes')),
    styles: new Float32Array(length('styles')),
    quads: new Float32Array(length('quads')),
    paths: new Float64Array(length('paths')),
  };
  const at = { anchors: 0, boxes: 0, styles: 0, quads: 0, paths: 0 };
  let labels = 0;

  for (const c of pieces) {
    out.anchors.set(c.anchors, at.anchors);
    out.boxes.set(c.boxes, at.boxes);
    out.styles.set(c.styles, at.styles);
    out.quads.set(c.quads, at.quads);
    out.paths.set(c.paths, at.paths);
    if (labels > 0)
      for (let q = at.quads; q < at.quads + c.quads.length; q += QUAD) out.quads[q] = (out.quads[q] ?? 0) + labels;
    at.anchors += c.anchors.length;
    at.boxes += c.boxes.length;
    at.styles += c.styles.length;
    at.quads += c.quads.length;
    at.paths += c.paths.length;
    labels += c.count;
  }

  return out;
};

/** The fields of a symbol layer's style the engine reads for the whole layer: a change of these alone sends them
 * without making the labels again */
const LAYER_FIELDS: ReadonlySet<string> = new Set(['opacity', 'minZoom', 'maxZoom', 'visible', 'occluded']);

/** Whether a change of style makes the labels again: one of its fields read per label changed */
const relabels = <P>(before: SymbolStyle<P>, after: SymbolStyle<P>): boolean =>
  Object.keys(after).some(
    (key) => !LAYER_FIELDS.has(key) && before[key as keyof SymbolStyle<P>] !== after[key as keyof SymbolStyle<P>],
  );

/**
 * What the symbol layer (`SymbolLayer`, declared in Rust, `symbols.api.ts`) does on the page: its features' texts
 * shaped with the map's glyphs, their icons laid out, the labels handed to the engine, which places them every frame.
 * A vector basemap's labels are made by the workers instead (`setLabels`)
 */
export abstract class SymbolLayerBase<P = Properties> extends Layer {
  protected style: SymbolStyle<P>;
  private list: Feature<P>[];
  /** Bumped by each change: a shaping that finished after a newer one began is dropped */
  private generation = 0;
  /** The style the labels were last made with */
  private shapedStyle: SymbolStyle<P> | undefined;
  private labels: Labels | undefined;
  /** Its labels made elsewhere (`setLabels`): its features and its style's functions not read */
  private prepared = false;
  /** CSS pixels within which a label's text is not shown again where the same text of the layer shows (`repeatTexts`;
   * none: no limit) */
  private repeatDistance: ((properties: P) => number) | undefined;
  /** A number for each text, the same for the same text (from 1), for the engine to tell labels apart (from one set
   * to the next, and a text repeated) */
  private readonly textNumbers = new Map<string, number>();

  constructor(
    private readonly host: GlyphHost,
    data: FeatureData<P>,
    style: SymbolStyle<P>,
  ) {
    super(host);
    this.list = featuresOf(data);
    this.style = style;
  }

  /**
   * @internal Labels made elsewhere, in place of features (a vector basemap's, made by the workers): its style's
   * functions are not read, its opacity, zooms, visibility and occlusion still are
   */
  setLabels(labels: Labels): void {
    this.prepared = true;
    this.generation += 1;
    this.labels = labels;
    if (this.id >= 0) this.send(this.map.engine, this.id);
    this.map.requestRender();
  }

  /**
   * @internal A text not shown within `distance` CSS pixels of the same text of the layer already shown: a vector
   * basemap's texts along lines, within half their `symbol-spacing` as MapLibre's (a street labelled once, not once
   * per piece and sidewalk). Given before the first labels
   */
  repeatTexts(distance: (properties: P) => number): void {
    this.repeatDistance = distance;
  }

  /** @internal `setData` */
  protected replaceData(data: FeatureData<P>): void {
    this.list = featuresOf(data);
    void this.update();
  }

  /** @internal `features()` */
  protected featureList(): Feature<P>[] {
    return [...this.list];
  }

  /** @internal `setStyle`: the layer's fields sent, the labels made again if a field read per label changed */
  protected sendStyle(engine: Engine, id: number, style: SymbolStyle<P>): void {
    this.sendLayer(engine, id);
    if (!this.prepared && (!this.shapedStyle || relabels(this.shapedStyle, style))) void this.update();
  }

  /** The runs of text of each feature (none for a feature filtered out) */
  private parts(features: readonly Feature<P>[]): TextPart[][] {
    const { text, font, filter } = this.style;

    return features.map((f, i): TextPart[] => {
      if (filter && !passes(filter, f.properties, i)) return [];

      const t = evaluate(text, f.properties, i);
      const own = evaluate(font, f.properties, i);

      // Each run in its font, the feature's by default
      return (typeof t === 'string' ? [{ text: t }] : t).map((p) => ({ ...p, font: p.font ?? own }));
    });
  }

  /** Shapes the labels (loading their glyphs first) and sends them */
  private async update(): Promise<void> {
    if (this.prepared) return;

    const generation = ++this.generation;
    const features = this.list;

    this.shapedStyle = this.style;

    const parts = this.parts(features);
    const byFont = new Map<string, Set<number>>();

    parts.flat().forEach((p) => {
      const key = p.font ?? DEFAULT_FONT;
      const set = byFont.get(key) ?? new Set<number>();

      codes([p]).forEach((code) => {
        set.add(code);
      });
      byFont.set(key, set);
    });

    const loaded = new Map<string, Map<number, Glyph>>();

    await Promise.all(
      [...byFont].map(async ([f, set]) => {
        loaded.set(f, await this.host.glyphs.load(f, set));
      }),
    );
    if (generation !== this.generation) return;

    // A slice of features at a time, a frame let through past `SLICE_MS`
    const pieces = [this.build(features, parts, loaded, 0, SLICE_FEATURES)];
    let since = performance.now();

    for (let from = SLICE_FEATURES; from < features.length; from += SLICE_FEATURES) {
      if (performance.now() - since > SLICE_MS) {
        await pause();
        if (generation !== this.generation) return;
        since = performance.now();
      }
      pieces.push(this.build(features, parts, loaded, from, from + SLICE_FEATURES));
    }
    this.labels = concat(pieces);
    // The icons packed for them
    this.host.icons.flush();
    if (this.id >= 0) this.send(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** The labels of the features `from` to `to` (excluded) */
  private build(
    features: readonly Feature<P>[],
    parts: TextPart[][],
    loaded: Map<string, Map<number, Glyph>>,
    from: number,
    to: number,
  ): Piece {
    const { font, size, anchor, offset, maxWidth, lineHeight, color, haloColor, haloWidth, overlap, placement } =
      this.style;
    const st = this.style;
    const icons = this.host.icons;
    const anchorList: number[] = [];
    const boxes: number[] = [];
    const styles: number[] = [];
    const iconQuads: number[] = [];
    const textQuads: number[] = [];
    const paths: number[] = [];
    let count = 0;

    features.slice(from, to).forEach((f, j) => {
      const i = from + j;
      const p = f.properties;
      const text = parts[i];
      const filtered = st.filter !== undefined && !passes(st.filter, p, i);
      const hasText = !!text?.length && text.some((t) => t.text);
      const iconName = filtered ? '' : evaluate(st.icon, p, i);
      const icon = iconName ? icons.get(iconName) : undefined;

      if (!hasText && !icon) return;

      // Shaped at its largest size; the engine scales by the zoom stops
      const shapedAt = (v: Size) => (typeof v === 'number' ? v : Math.max(...v.map(([, x]) => x), 1e-6));
      const scaleOf = (v: Size, at: number): Size =>
        typeof v === 'number' ? 1 : v.map(([z, x]): [number, number] => [z, x / at]);
      const s0 = evaluate(size, p, i);
      const shaped = shapedAt(s0);
      const scale = scaleOf(s0, shaped);
      const shaping =
        hasText && text
          ? shape(text, (name) => loaded.get(name), {
              font: evaluate(font, p, i),
              size: shaped,
              // Along a line, one line of text (MapLibre does not wrap it)
              maxWidth: evaluate(placement, p, i) === 'line' ? Number.POSITIVE_INFINITY : evaluate(maxWidth, p, i),
              lineHeight: evaluate(lineHeight, p, i),
              anchor: evaluate(anchor, p, i),
              offset: evaluate(offset, p, i),
            })
          : undefined;
      const s: Shaping | undefined = shaping?.quads.length ? shaping : undefined;

      if (!s && !icon) return;

      const along = evaluate(placement, p, i) === 'line';
      const textFlags =
        overlapFlags(evaluate(overlap, p, i), FLAG.textOverlap, FLAG.textIgnore) |
        (evaluate(st.textOptional, p, i) ? FLAG.textOptional : 0) |
        (s ? FLAG.text : 0);
      // The icon: beside its text, or stretched around it (then scaled and turned with it)
      const { iconScale, iconBox, iconColor, quads, iconTurns, fitted, iconFlags } = ((): LaidIcon => {
        const none: LaidIcon = {
          iconScale: 1,
          iconBox: [0, 0, 0, 0],
          iconColor: [0, 0, 0, 0],
          quads: [],
          iconTurns: false,
          fitted: false,
          iconFlags: 0,
        };

        if (!icon) return none;

        const fit = evaluate(st.iconTextFit, p, i);
        const fitted = fit !== 'none' && s !== undefined;
        const i0 = evaluate(st.iconSize, p, i);
        const iconShaped = fitted ? 1 : shapedAt(i0);
        const iconScale = fitted ? scale : scaleOf(i0, iconShaped);
        const laid = layoutIcon(icon, {
          size: iconShaped,
          anchor: evaluate(st.iconAnchor, p, i),
          offset: evaluate(st.iconOffset, p, i),
          rotate: evaluate(st.iconRotate, p, i),
          fit,
          padding: evaluate(st.iconTextFitPadding, p, i),
          text: s?.layout,
        });
        const laidOut = { ...none, fitted, iconScale, quads: laid.quads };

        if (!laid.quads.length) return laidOut;

        const iconFlags =
          FLAG.icon |
          overlapFlags(evaluate(st.iconOverlap, p, i), FLAG.iconOverlap, FLAG.iconIgnore) |
          (evaluate(st.iconOptional, p, i) ? FLAG.iconOptional : 0);
        const alignment = evaluate(st.iconRotationAlignment, p, i);
        const [r, g, b, a] = parseColor(evaluate(st.iconColor, p, i));

        return {
          ...laidOut,
          iconFlags: iconFlags | (fitted ? FLAG.iconUpright : 0),
          iconTurns: alignment === 'map' || (alignment === 'auto' && along),
          iconBox: [
            laid.box[0] - ICON_PADDING,
            laid.box[1] - ICON_PADDING,
            laid.box[2] + ICON_PADDING,
            laid.box[3] + ICON_PADDING,
          ],
          iconColor: [r, g, b, a * clamp(evaluate(st.iconOpacity, p, i), 0, 1)],
        };
      })();
      const flags = textFlags | iconFlags;

      if (!(flags & (FLAG.text | FLAG.icon))) return;

      const halo = s ? evaluate(haloWidth, p, i) : 0;
      const fill = parseColor(evaluate(color, p, i));
      const haloRgba = parseColor(evaluate(haloColor, p, i));
      // The collision box: the ink, with the halo and a little room
      const pad = halo + 1;
      const textBox = s ? [s.box[0] - pad, s.box[1] - pad, s.box[2] + pad, s.box[3] + pad] : [0, 0, 0, 0];
      const repeat = s && text && this.repeatDistance ? Math.max(0, this.repeatDistance(p)) : 0;
      const textNumber = text ? this.textNumber(text.map((t) => t.text).join('')) : 0;

      for (const { at, along: line, path, pathAnchor = 0 } of anchors(f.geometry)) {
        const label = count++;
        const [x, y] = toMercator(at);

        anchorList.push(x, y);

        // The text along its line, kept upright; the icon turning with the map (along its line, or with the east at a
        // point), or with its text when fitted to it
        const textAlong = along && line !== undefined && s !== undefined;
        const iconAlong = (flags & FLAG.icon) !== 0 && (fitted ? textAlong : iconTurns);
        // The direction of its line in Mercator (y towards the south)
        const end = line && (textAlong || iconAlong) ? toMercator([at[0] + line[0], at[1] + line[1]]) : undefined;
        const direction: [number, number] = end ? [end[0] - x, end[1] - y] : [iconAlong ? 1 : 0, 0];
        // A text alone along its line follows its bends (with an icon, both stay straight)
        const curved = textAlong && !(flags & FLAG.icon) && path !== undefined && path.length >= 2;
        const alongFlags =
          (textAlong ? FLAG.textAlong : 0) | (iconAlong ? FLAG.iconAlong : 0) | (curved ? FLAG.textCurved : 0);
        const labelFlags = flags | (direction[0] === 0 && direction[1] === 0 ? 0 : alongFlags);

        if (curved && path) {
          paths.push(path.length, pathAnchor);
          for (const p of path) paths.push(...toMercator(p));
        } else {
          paths.push(0, 0);
        }

        boxes.push(...textBox);
        styles.push(
          ...fill,
          ...haloRgba,
          halo,
          labelFlags,
          ...direction,
          ...stops(scale),
          ...iconBox,
          ...iconColor,
          ...stops(iconScale),
          Math.max(0, Number(evaluate(st.height, p, i)) || 0),
          textNumber,
          repeat,
        );
        for (const q of quads) iconQuads.push(label, ...q);
        if (s) for (const q of s.quads) textQuads.push(label, ...q, 0);
      }
    });

    return {
      anchors: Float64Array.from(anchorList),
      boxes: Float32Array.from(boxes),
      styles: Float32Array.from(styles),
      // The icons under the texts
      quads: Float32Array.from([...iconQuads, ...textQuads]),
      paths: Float64Array.from(paths),
      count,
    };
  }

  /** The number of a text (`textNumbers`) */
  private textNumber(text: string): number {
    const known = this.textNumbers.get(text);

    if (known !== undefined) return known;

    const number = this.textNumbers.size + 1;

    this.textNumbers.set(text, number);

    return number;
  }

  private send(engine: Engine, id: number): void {
    const l = this.labels;

    if (l) engine.setSymbols(id, l.anchors, l.boxes, l.styles, l.quads, l.paths);
    this.sendLayer(engine, id);
  }

  private sendLayer(engine: Engine, id: number): void {
    const { opacity, minZoom, maxZoom, visible, occluded } = this.style;

    // The sizes are per label; the layer's own scale stays 1
    engine.setSymbolLayer(
      id,
      Float32Array.from(stops(1)),
      Float32Array.from(stops(opacity)),
      minZoom,
      maxZoom,
      visible,
      occluded,
    );
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addSymbols();

    if (this.labels) this.send(engine, id);
    else {
      this.sendLayer(engine, id);
      // The first shaping, once the id is known
      queueMicrotask(() => void this.update());
    }

    return id;
  }
}
