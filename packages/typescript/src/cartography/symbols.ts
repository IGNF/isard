/**
 * Text labels and icons from GeoJSON: at points, at the middle of lines, at the center of polygons. Their style read
 * for each feature (`style/values.ts`), shaped by the engine (`isard_layers::labels::features`), placed by it every
 * frame with collisions shared by all symbol layers (the top layer first, each layer in data order), drawn with a
 * halo, standing on the relief. The icons are the map's images (`map.addImage`, a vector basemap's sprite), beside
 * their text or stretched around it.
 */

import {
  type Feature,
  type FeatureData,
  featuresOf,
  type Geometry,
  type Position,
  type Properties,
  type Size,
  type Styled,
} from '../data/features.ts';
import type { SymbolStyle } from '../generated/cartography/symbols.ts';
import type { Overlap } from '../generated/types.ts';
import type { Engine, FeatureLabels } from '../generated/wasm/isard_webgpu.js';
import { Layer } from '../layers/layers.ts';
import { listOf, stops, styleValues } from '../style/values.ts';
import type { LayerHost } from '../types.ts';
import { colorOf } from '../util/color.ts';
import { isRecord } from '../util/guards.ts';
import type { Glyphs } from './glyphs.ts';
import type { Icon, Icons } from './icons.ts';

/** Where a label may stand (degrees), as the engine reads it: the lists left out are empty */
interface Places {
  points?: Position[];
  lines?: Position[][];
  /** The outer ring of each polygon: from which to which (excluded) of the rings of the labels (`Rings`) */
  rings?: [from: number, to: number];
}

/** The outer rings of the polygons labelled, flat: they are the features' whole outlines, long to write as text */
class Rings {
  /** Longitudes and latitudes, interleaved */
  readonly #positions: number[] = [];
  /** Where each ring starts (in positions), and the end */
  readonly #start = [0];

  /** Adds the outer ring of each polygon: which rings they are */
  add(polygons: readonly Position[][][]): [from: number, to: number] {
    const from = this.#start.length - 1;

    for (const [outline = []] of polygons) {
      for (const [x, y] of outline) this.#positions.push(x, y);
      this.#start.push(this.#positions.length / 2);
    }

    return [from, this.#start.length - 1];
  }

  /** As the engine takes them (`labelFeatures`) */
  arrays(): RingArrays {
    return { positions: Float64Array.from(this.#positions), start: Uint32Array.from(this.#start) };
  }
}

interface RingArrays {
  positions: Float64Array;
  start: Uint32Array;
}

/** Features' labels as the engine reads them (`labelFeatures`) */
interface StyledLabels {
  labels: FeatureLabel[];
  rings: RingArrays;
  /** The map's images their icons name, by name */
  images: Record<string, Icon>;
}

/** Where a geometry is labelled, as the engine reads it (`isard_layers::labels::features`): its points, a label
 * each; its lines, a label at the middle of the longest; its polygons' outer rings, added to `rings`, a label at the
 * center of the largest. A collection's members are labelled each on its own */
const placesOf = (geometry: Geometry | null, rings: Rings): Places[] => {
  if (!geometry) return [];
  switch (geometry.type) {
    case 'Point':
      return [{ points: [geometry.coordinates] }];
    case 'MultiPoint':
      return [{ points: geometry.coordinates }];
    case 'LineString':
      return [{ lines: [geometry.coordinates] }];
    case 'MultiLineString':
      return [{ lines: geometry.coordinates }];
    case 'Polygon':
      return [{ rings: rings.add([geometry.coordinates]) }];
    case 'MultiPolygon':
      return [{ rings: rings.add(geometry.coordinates) }];
    case 'GeometryCollection':
      return geometry.geometries.flatMap((member) => placesOf(member, rings));
  }
};

/** A feature's label as the engine reads it (`isard_layers::labels::features`): its style evaluated, null where an
 * expression gives no value (the engine then takes its default), its places */
interface FeatureLabel extends Places {
  parts: { text: string; scale?: number | undefined; font: string | null }[];
  font: string | null;
  size: Size | null;
  alongLine: boolean;
  /** CSS colors; for null, the text's is black and the halo's white */
  color: string | null;
  haloColor: string | null;
  haloWidth: number | null;
  anchor: string | null;
  offset: [number, number] | null;
  maxWidth: number | null;
  lineHeight: number | null;
  overlap: Overlap | null;
  textOptional: boolean | null;
  height: number;
  /** Absent: no icon, or its image not in the map (yet) */
  icon?:
    | {
        image: string;
        size: Size | null;
        anchor: string | null;
        offset: [number, number] | null;
        rotate: number | null;
        withMap: boolean;
        overlap: Overlap | null;
        optional: boolean | null;
        fit: string | null;
        padding: [number, number, number, number] | null;
        /** Black for null */
        color: string | null;
        opacity: number | null;
      }
    | undefined;
}

/** The map's glyphs and icons, for a layer */
export interface GlyphHost extends LayerHost {
  readonly glyphs: Glyphs;
  readonly icons: Icons;
}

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
 * its turn (`QUAD_FLOATS`, `isard_graphic_engine::scene::text`) */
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

/** Refuses a color that is the same for every label and is not a CSS color; a feature's own is black then */
const checkColors = <P>(style: SymbolStyle<P>): void => {
  (['color', 'haloColor', 'iconColor'] as const).forEach((option) => {
    const color = style[option];

    if (typeof color === 'string') colorOf(option, color);
  });
};

/** Whether a change of style makes the labels again: one of its fields read per label changed */
const relabels = <P>(before: SymbolStyle<P>, after: SymbolStyle<P>): boolean =>
  Object.keys(after).some(
    (key) => !LAYER_FIELDS.has(key) && before[key as keyof SymbolStyle<P>] !== after[key as keyof SymbolStyle<P>],
  );

/**
 * What the symbol layer (`SymbolLayer`, declared in Rust, `generated/cartography/symbols.ts`) does on the page: its
 * style evaluated for each feature (its values may be functions of the feature), the labels shaped by the engine with
 * the map's glyphs and their icons laid out (`labelFeatures`), then handed to the engine, which places them every frame
 */
export abstract class SymbolLayerBase<P = Properties> extends Layer {
  protected style: SymbolStyle<P>;
  private list: Feature<P>[];
  /** Bumped by each change: a labelling that finished after a newer one began is dropped */
  private generation = 0;
  /** The next labelling, for the glyph ranges a passing failure kept away */
  private again: ReturnType<typeof setTimeout> | undefined;
  /** The style the labels were last made with */
  private shapedStyle: SymbolStyle<P> | undefined;
  private labels: Labels | undefined;
  /** The labels are of the data and style given last; not while they are made, nor after the GPU was lost meanwhile (no
   * engine to shape them) */
  private current = false;
  /** The images its icons named when last labelled, there or not */
  private readonly images = new Set<string>();
  /** The icons its labels draw, whose places in the atlas are theirs (`Icons.hold`) */
  private icons: ReadonlySet<Icon> = new Set();
  /** A labelling is about to start for the images changed (`imageChanged`) */
  private relabelling = false;

  constructor(
    private readonly host: GlyphHost,
    data: FeatureData<P>,
    style: SymbolStyle<P>,
  ) {
    super(host);
    this.list = featuresOf(data);
    this.style = style;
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
    checkColors(style);
    this.sendLayer(engine, id);
    if (!this.shapedStyle || relabels(this.shapedStyle, style)) void this.update();
  }

  /** @internal The map's image `name` was added, replaced or removed: labelled again if an icon names it, once for the
   * images changed in the same task */
  imageChanged(name: string): void {
    if (this.relabelling || !this.images.has(name)) return;
    this.relabelling = true;
    queueMicrotask(() => {
      this.relabelling = false;
      if (!this.removed) void this.update();
    });
  }

  /** Makes the labels, a slice of features at a time, and sends them */
  private async update(): Promise<void> {
    const generation = ++this.generation;
    const features = this.list;
    const pieces: Piece[] = [];
    const icons = new Set<Icon>();
    // Let go of at the end: the icons of this labelling if it is dropped, else those of the labels it replaces
    let unused: ReadonlySet<Icon> = icons;
    let since = performance.now();

    this.shapedStyle = this.style;
    this.current = false;
    this.images.clear();

    try {
      // A frame let through past `SLICE_MS`
      for (let from = 0; from < features.length; from += SLICE_FEATURES) {
        if (performance.now() - since > SLICE_MS) {
          await pause();
          if (generation !== this.generation) return;
          since = performance.now();
        }

        const piece = await this.labelled(this.styled(features, from, from + SLICE_FEATURES, icons), generation);

        if (!piece) return;
        pieces.push(piece);
      }
      this.labels = concat(pieces);
      this.current = true;
      if (this.id >= 0) this.send(this.map.engine, this.id);
      if (!this.removed) {
        unused = this.icons;
        this.icons = icons;
      }
      this.map.requestRender();
    } finally {
      this.letGo(unused);
    }
  }

  /** Its labels no longer draw `icons` */
  private letGo(icons: ReadonlySet<Icon>): void {
    icons.forEach((icon) => {
      this.host.icons.letGo(icon);
    });
  }

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal The layer is removed or the map destroyed: its icons' places are no longer its own */
  override dispose(): void {
    super.dispose();
    this.letGo(this.icons);
    this.icons = new Set();
  }

  /**
   * The labels of features as the engine shapes them (`styled`), their glyph ranges fetched first when it lacks some;
   * undefined once the layer changed meanwhile or while the map has no engine (after a GPU loss)
   */
  private async labelled({ labels, rings, images }: StyledLabels, generation: number): Promise<Piece | undefined> {
    const features = JSON.stringify(labels);
    const index = JSON.stringify(images);

    // At most twice: the ranges fetched are read, and those that failed are blank meanwhile
    for (let attempt = 0; attempt < 2; attempt += 1) {
      // Undefined from the stand-in engine between a GPU loss and the next
      const made: FeatureLabels | undefined = this.map.engine.labelFeatures(
        features,
        rings.start,
        rings.positions,
        index,
      );

      if (!made) return undefined;

      const fonts = made.missingFonts();

      if (fonts.length === 0) {
        const anchors = made.anchors();
        const piece = {
          anchors,
          boxes: made.boxes(),
          styles: made.styles(),
          quads: made.quads(),
          paths: made.paths(),
          count: anchors.length / 2,
        };

        made.free();

        return piece;
      }

      const starts = made.missingStarts();

      made.free();

      const pauseMs = await this.host.glyphs.load(fonts, starts);

      if (generation !== this.generation) return undefined;
      if (pauseMs !== undefined) this.labelAgain(pauseMs);
    }

    return undefined;
  }

  /** Labels again in `pause` ms, once at a time: the glyph ranges that failed may answer then */
  private labelAgain(pause: number): void {
    clearTimeout(this.again);
    this.again = setTimeout(() => {
      if (!this.removed) void this.update();
    }, pause);
  }

  /** The labels of the features `from` to `to` (excluded) as the engine reads them, and the map's images their icons
   * name (their places in the icon atlas and how they stretch, a sprite's index), each held and added to `held`; a
   * feature filtered out, or with neither text nor icon, has none */
  private styled(features: readonly Feature<P>[], from: number, to: number, held: Set<Icon>): StyledLabels {
    const { filter, ...st } = this.style;
    const labels: FeatureLabel[] = [];
    const rings = new Rings();
    const images: Record<string, Icon> = {};

    const slice = features.slice(from, to);
    const values = styleValues(st, listOf(slice), filter, from);

    slice.forEach((f, i) => {
      if (!values.keeps(i)) return;

      const read = <T>(value: Styled<T, P>): T | null => values.of(value, i);
      const text = read(st.text);
      const font = read(st.font);
      const runs = Array.isArray(text) ? text.filter(isRecord) : [{ text: String(text ?? '') }];
      // Each run in its font, the feature's by default
      const parts = runs.map((run) => ({ ...run, font: run.font ?? font }));
      const iconName = read(st.icon) ?? '';
      const icon = iconName ? this.host.icons.get(iconName) : undefined;

      if (iconName) this.images.add(iconName);

      if (!parts.some((t) => t.text) && !icon) return;
      if (icon) images[iconName] = icon;
      if (icon && !held.has(icon)) {
        held.add(icon);
        this.host.icons.hold(icon);
      }

      const alongLine = read(st.placement) === 'line';
      const alignment = read(st.iconRotationAlignment) ?? 'auto';
      const label: Omit<FeatureLabel, keyof Places> = {
        parts,
        font,
        size: read(st.size),
        alongLine,
        color: read(st.color) ?? null,
        haloColor: read(st.haloColor) ?? null,
        haloWidth: read(st.haloWidth),
        anchor: read(st.anchor),
        offset: read(st.offset),
        maxWidth: read(st.maxWidth),
        lineHeight: read(st.lineHeight),
        overlap: read(st.overlap),
        textOptional: read(st.textOptional),
        height: Number(read(st.height)) || 0,
        icon: icon && {
          image: iconName,
          size: read(st.iconSize),
          anchor: read(st.iconAnchor),
          offset: read(st.iconOffset),
          rotate: read(st.iconRotate),
          // Turned with the map: along its line, or with the east at a point
          withMap: alignment === 'map' || (alignment === 'auto' && alongLine),
          overlap: read(st.iconOverlap),
          optional: read(st.iconOptional),
          fit: read(st.iconTextFit),
          padding: read(st.iconTextFitPadding),
          color: read(st.iconColor) ?? null,
          opacity: read(st.iconOpacity),
        },
      };

      for (const places of placesOf(f.geometry, rings)) labels.push({ ...label, ...places });
    });

    return { labels, rings: rings.arrays(), images };
  }

  private send(engine: Engine, id: number): void {
    const l = this.labels;

    if (l) engine.setSymbols(id, l.anchors, l.boxes, l.styles, l.quads, l.paths);
    this.sendLayer(engine, id);
  }

  private sendLayer(engine: Engine, id: number): void {
    const { opacity, minZoom, maxZoom, visible, occluded } = this.style;

    // The sizes are per label; the layer's own scale stays 1
    engine.setSymbolLayer(id, stops(1), stops(opacity), minZoom, maxZoom, visible, occluded);
  }

  /** @internal */
  protected create(engine: Engine): number {
    checkColors(this.style);

    const id = engine.addSymbols();

    if (this.labels) this.send(engine, id);
    else this.sendLayer(engine, id);
    // The first labelling, or one the loss of the GPU stopped, once the id is known
    if (!this.current) queueMicrotask(() => void this.update());

    return id;
  }
}
