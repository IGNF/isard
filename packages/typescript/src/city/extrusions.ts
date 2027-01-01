/**
 * Extruded polygons (buildings), styled per feature like the other feature layers, coming in tiles (or one set): an
 * application loading a tiled source (BD TOPO vector tiles…) hands each tile's buildings to `setTile` and drops them
 * with `removeTile`. Colored by their color, by a value per building through the ramp (water at a building), or by
 * the node values of a network layer (`linkNetwork`: the travel time to each building, recolored with the network).
 */

import { fillArrays, type GeometryColumns } from '../data/columns.ts';
import {
  type Feature,
  type FeatureData,
  type Filter,
  featuresOf,
  identitiesOf,
  type Properties,
  polygonGeometry,
  propertiesJson,
  readsIdentities,
  readsProperties,
  styleJson,
} from '../data/features.ts';
import type { ExtrusionStyle } from '../generated/city/extrusions.ts';
import type { NetworkLayer } from '../generated/networks/network.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { Layer, sendDrape } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import { type FeatureList, styleValues } from '../style/values.ts';
import type { Drape } from '../types.ts';
import { report } from '../util/report.ts';

/** Key of a tile of extrusions (see `ExtrusionLayer.setTile`) */
export type TileKey = string | number;

/**
 * Polygons as typed arrays, for tiles decoded in a worker (no GeoJSON in between): points in Mercator [0, 1] (x, y
 * interleaved, y towards the south), the first point of each ring and the first ring of each polygon (one more entry
 * than rings and polygons; the first ring of a polygon is its outline), the feature of each polygon
 */
export interface PolygonArrays {
  points: Float64Array;
  ringStart: Uint32Array;
  polygonStart: Uint32Array;
  feature: Uint32Array;
}

interface Tile<P> {
  /** Batch number in the engine: tiles are drawn, and their features numbered for picking, in this order */
  batch: number;
  /** The properties of the features, which the style reads */
  properties: P[];
  features: Feature<P>[] | undefined;
  arrays: PolygonArrays | undefined;
  values: Float32Array | undefined;
  anchors: Float32Array | undefined;
  /** Given while the page is hidden: sent whole, its style and its values with it, as the next frame is drawn */
  waits?: boolean;
  /** Whether the engine has its properties, for the style that reads them (again once the batch is sent anew) */
  propertiesSent?: boolean;
  /** Whether the engine has its features' geometry types and ids, for the style that reads them (as above) */
  identitiesSent?: boolean;
}

/** Sends the engine something of extrusion layer `id`, all that the style's functions give for it known already */
type Send = (engine: Engine, id: number) => void;

/** A tile's buildings as its style is evaluated for them: polygons, those of arrays without an id */
const buildingsOf = <P>({ properties, features }: Tile<P>): FeatureList<P> => ({
  properties,
  feature: (index) => features?.[index] ?? { geometry: { type: 'Polygon', coordinates: [] } },
});

/** The tile holding building `index` of `tiles`, and its index there: the engine numbers the buildings one batch after
 * the other */
const findBuilding = <P>(tiles: Iterable<Tile<P>>, index: number): { tile: Tile<P>; index: number } | undefined => {
  let rest = index;

  for (const tile of [...tiles].sort((a, b) => a.batch - b.batch)) {
    if (rest < tile.properties.length) return { tile, index: rest };
    rest -= tile.properties.length;
  }

  return undefined;
};

/** Building `index` of `tiles` (`findBuilding`): the feature given, or one made of its properties */
const buildingIn = <P>(tiles: Iterable<Tile<P>>, index: number): Feature<P> | undefined => {
  const found = findBuilding(tiles, index);
  const properties = found?.tile.properties[found.index];

  if (!found || properties === undefined) return undefined;

  return found.tile.features?.[found.index] ?? { type: 'Feature', properties, geometry: null };
};

/** TileKey of the set given as `data` */
const DATA = Symbol('data');

/** What the extrusion layer keeps and sends to the engine: its buildings by tile, each tile a batch of the engine, the
 * network coloring them, the raster draped on their roofs; its public methods are the generated `ExtrusionLayer`'s
 * (`generated/city/extrusions.ts`) */
export abstract class ExtrusionLayerBase<P = Properties> extends Layer {
  private readonly tiles = new Map<TileKey | typeof DATA, Tile<P>>();
  private nextBatch = 1;
  /** The tiles the engine has, by batch */
  readonly #sent = new Map<number, Tile<P>>();
  /** Those it had in the last frame drawn, from the first change since to the next frame: a pick numbers the buildings
   * as that frame did */
  #drawn: readonly Tile<P>[] | undefined;
  private network: { layer: NetworkLayer; max: number } | undefined;

  private drape: Drape | undefined;

  /** @internal */
  constructor(
    map: GeoMap,
    data: FeatureData<P> | undefined,
    private style: ExtrusionStyle<P>,
    creation: { drape?: Drape | undefined },
  ) {
    super(map);
    this.drape = creation.drape;
    this.whenRemoved.push(map.clock.watch(() => this.timeChanged()));
    if (data) {
      const features = featuresOf(data);
      const properties = features.map((f) => f.properties);

      this.tiles.set(DATA, {
        batch: 0,
        properties,
        features,
        arrays: undefined,
        values: undefined,
        anchors: undefined,
      });
    }
  }

  /** @internal `setDrape` */
  protected drapeWith(drape: Drape | undefined): void {
    this.drape = drape;
    sendDrape(this.map.engine, this.id, drape);
    this.map.requestRender();
  }

  /** @internal `setData` */
  protected replaceData(data: FeatureData<P>): void {
    const features = featuresOf(data);

    this.put(
      DATA,
      features.map((f) => f.properties),
      features,
      undefined,
    );
  }

  /** @internal Replaces the set given as `data` by buildings already in columns, in Mercator, and their properties
   * (a WFS followed, `map.followWfs`) */
  setColumns(geometry: GeometryColumns, properties: P[]): void {
    this.put(DATA, properties, undefined, fillArrays(geometry));
  }

  /** @internal `setTile` */
  protected putTile(key: TileKey, data: FeatureData<P> | { arrays: PolygonArrays; properties: P[] }): void {
    if ('arrays' in data) this.put(key, data.properties, undefined, data.arrays);
    else {
      const features = featuresOf(data);

      this.put(
        key,
        features.map((f) => f.properties),
        features,
        undefined,
      );
    }
  }

  /** @internal `removeTile` */
  protected dropTile(key: TileKey): void {
    const tile = this.tiles.get(key);

    if (!tile) return;
    this.takeOff(this.map.engine, this.id, key, tile);
    this.map.requestRender();
  }

  private takeOff(engine: Engine, id: number, key: TileKey | typeof DATA, { batch }: Tile<P>): void {
    this.tiles.delete(key);
    this.keepDrawn();
    this.#sent.delete(batch);
    engine.removeExtrusionBatch(id, batch);
  }

  /** @internal `tileKeys` */
  protected keysOfTiles(): TileKey[] {
    return [...this.tiles.keys()].filter((k): k is TileKey => k !== DATA);
  }

  /** @internal `properties` */
  protected propertiesOf(key?: TileKey): readonly P[] {
    return this.tiles.get(key ?? DATA)?.properties ?? [];
  }

  /** @internal `featureAt` */
  protected featureOf(index: number): Feature<P> | undefined {
    return buildingIn(this.tiles.values(), index);
  }

  /** @internal */
  override numbering(): (index: number) => Feature<P> | undefined {
    const tiles = this.#drawn ?? [...this.#sent.values()];

    return (index) => buildingIn(tiles, index);
  }

  /** The tiles of the last frame drawn kept, before the first change since */
  private keepDrawn(): void {
    if (this.#drawn) return;
    this.#drawn = [...this.#sent.values()];
    this.map.beforeNextFrame(this.#forgetDrawn);
  }

  readonly #forgetDrawn = (): void => {
    this.#drawn = undefined;
  };

  /** @internal `tileAt` */
  protected tileOf(index: number): { key: TileKey | undefined; index: number } | undefined {
    const found = findBuilding(this.tiles.values(), index);
    const [key] = [...this.tiles].find(([, tile]) => tile === found?.tile) ?? [];

    return found && { key: key === DATA ? undefined : key, index: found.index };
  }

  /** @internal `setStyle`: refused, or a function of it throwing for a building, it changes nothing */
  protected restyle(style: Partial<ExtrusionStyle<P>>): void {
    if (this.unchanged(this.style, style)) return;

    const before = this.style;
    const engine = this.map.engine;
    // The roofs are geometry: the blocks built again
    const reshaped = style.roof !== undefined || style.roofHeight !== undefined;
    const restyled = [...this.tiles.values()].filter((tile) => !tile.waits);
    const sends: Send[] = [];

    this.style = { ...before, ...style };
    try {
      this.checkStyle(engine, style);
      this.checkWaiting(style);
      sends.push(...restyled.map((tile) => (reshaped ? this.prepareTile(tile) : this.prepareStyle(tile))));
    } catch (error) {
      this.style = before;
      throw error;
    }
    sends.forEach((send) => {
      send(engine, this.id);
    });
    engine.setFacades(this.id, this.style.facades);
    this.map.requestRender();
  }

  /** @internal `setVisible` */
  protected showing(visible: boolean): void {
    this.restyle({ visible });
  }

  /** @internal `setFilter` */
  protected filtering(filter: Filter<P> | undefined): void {
    this.restyle({ filter });
  }

  /** @internal `setValues` */
  protected putValues(values: Float32Array | undefined, key?: TileKey): void {
    const tile = this.tiles.get(key ?? DATA);

    if (!tile) return;
    tile.values = values;
    if (!tile.waits) {
      this.map.engine.setFeatureValues(
        this.id,
        values ?? new Float32Array(tile.properties.length).fill(Number.NaN),
        tile.batch,
      );
    }
    this.map.requestRender();
  }

  /** @internal `linkNetwork` */
  protected link(network: NetworkLayer | undefined, max = Number.POSITIVE_INFINITY): void {
    this.network = network && { layer: network, max };
    this.sendLink(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal `setAnchors` */
  protected putAnchors(anchors: Float32Array, key?: TileKey): void {
    const tile = this.tiles.get(key ?? DATA);

    if (!tile) return;
    tile.anchors = anchors;
    if (!tile.waits) this.map.engine.setExtrusionAnchors(this.id, tile.batch, anchors);
    this.map.requestRender();
  }

  private put(
    key: TileKey | typeof DATA,
    properties: P[],
    features: Feature<P>[] | undefined,
    arrays: PolygonArrays | undefined,
  ): void {
    const old = this.tiles.get(key);
    const tile: Tile<P> = {
      batch: old?.batch ?? (key === DATA ? 0 : this.nextBatch++),
      properties,
      features,
      arrays,
      values: undefined,
      anchors: undefined,
      // A hidden page draws no frame, and the GPU's memory is given back after a frame: tiles sent at each call would
      // pile up there
      waits: document.hidden,
    };

    // The style throws for one of its buildings: the tile there before stays
    const send = tile.waits ? undefined : this.prepareTile(tile);

    this.tiles.set(key, tile);
    if (send) send(this.map.engine, this.id);
    else this.map.beforeNextFrame(this.#sendWaiting);
    this.map.requestRender();
  }

  /** The tiles waiting for a frame, sent as it is about to be drawn */
  readonly #sendWaiting = (): void => {
    if (!this.removed) this.sendWaiting(this.map.engine, this.id);
  };

  /** Sends the tiles that wait. One the style throws for is reported, the one drawn before in its place kept, else
   * taken off: the others are drawn, and the layer can still be hidden, filtered and styled */
  private sendWaiting(engine: Engine, id: number): void {
    this.tiles.forEach((tile, key) => {
      if (!tile.waits) return;
      try {
        this.prepareTile(tile)(engine, id);
      } catch (error) {
        report(error);
        this.putBack(engine, id, key, tile);
      }
    });
  }

  /** Puts the tile the engine has back in the place of `refused`, in the layer's style now; none, or refused too: taken
   * off */
  private putBack(engine: Engine, id: number, key: TileKey | typeof DATA, refused: Tile<P>): void {
    const drawn = this.#sent.get(refused.batch);

    if (!drawn) {
      this.takeOff(engine, id, key, refused);

      return;
    }
    try {
      this.prepareTile(drawn)(engine, id);
      this.tiles.set(key, drawn);
    } catch (error) {
      report(error);
      this.takeOff(engine, id, key, refused);
    }
  }

  /** The map's time changed: the buildings standing then, if others */
  private timeChanged(): void {
    if (this.style.time && this.id >= 0 && this.map.engine.setFeatureTime(this.id, this.map.clock.time))
      this.map.requestRender();
  }

  /** A tile's buildings, their style and their values, to send */
  private prepareTile(tile: Tile<P>): Send {
    const g = tile.arrays ?? polygonGeometry(tile.features ?? []);
    const { roofs, heights } = this.roofsOf(tile);
    const sendStyle = this.prepareStyle(tile);

    return (engine, id) => {
      this.keepDrawn();
      engine.setExtrusionBatch(
        id,
        tile.batch,
        g.points,
        g.ringStart,
        g.polygonStart,
        g.feature,
        tile.properties.length,
        roofs,
        heights,
      );
      this.#sent.set(tile.batch, tile);
      tile.waits = false;
      // A batch sent anew: the engine forgot its properties and its identities
      tile.propertiesSent = false;
      tile.identitiesSent = false;
      sendStyle(engine, id);
      if (tile.values) engine.setFeatureValues(id, tile.values, tile.batch);
      if (tile.anchors) engine.setExtrusionAnchors(id, tile.batch, tile.anchors);
    };
  }

  /** Each building's roof as the style names it, and its height, not a number where the style gives none (the engine
   * makes it as its slopes do, where 0 would flatten it); none: all flat */
  private roofsOf(tile: Tile<P>): { roofs: string[]; heights: Float32Array } {
    const { roof, roofHeight } = this.style;

    if (roof === 'flat') return { roofs: [], heights: new Float32Array() };

    const values = styleValues({ roof, roofHeight }, buildingsOf(tile));

    return {
      roofs: tile.properties.map((_, i) => values.of(roof, i) ?? 'flat'),
      heights: Float32Array.from(tile.properties, (_, i) => values.of(roofHeight, i) ?? Number.NaN),
    };
  }

  /** A tile's style to send, evaluated in the engine for each building (`isard_layers::feature_layers::style`): its
   * ramp and layer-wide style with it, the buildings' properties first when it reads them */
  private prepareStyle(tile: Tile<P>): Send {
    const style = this.evaluatedStyle(this.style);
    const properties = (index: number) => tile.properties[index];
    const count = tile.properties.length;
    const json = styleJson(style, properties, count);

    return (engine, id) => {
      if (readsProperties(style) && !tile.propertiesSent) {
        engine.setFeatureProperties(id, propertiesJson(properties, count), tile.batch);
        tile.propertiesSent = true;
      }
      // Buildings given as arrays have no id, and are the polygons the engine takes them for
      if (tile.features && !tile.identitiesSent && readsIdentities(Object.values(style))) {
        const { types, ids } = identitiesOf((i) => tile.features?.[i], count);

        engine.setFeatureIdentities(id, types, ids, tile.batch);
        tile.identitiesSent = true;
      }
      engine.styleFeatures(id, 'extrusions', json, this.map.clock.time, tile.batch);
    };
  }

  /** What the engine evaluates of a style for each building: all of it but the roofs, sent as geometry, and the
   * façades */
  private evaluatedStyle(style: Partial<ExtrusionStyle<P>>) {
    const { color, height, base, opacity, minZoom, maxZoom, visible, filter, time, ramp } = style;

    return { color, height, base, opacity, minZoom, maxZoom, visible, filter, time, ramp };
  }

  /** Has the engine read the style given: what it refuses is now, before any tile is sent */
  private checkStyle(engine: Engine, given: Partial<ExtrusionStyle<P>>): void {
    engine.checkFeatureStyle(
      'extrusions',
      styleJson(this.evaluatedStyle(given), () => undefined, 0),
    );
  }

  /** Calls the functions of the style given for the tiles that wait for a frame: one that throws does now */
  private checkWaiting(given: Partial<ExtrusionStyle<P>>): void {
    const style = this.evaluatedStyle(given);
    const reshaped = given.roof !== undefined || given.roofHeight !== undefined;

    this.tiles.forEach((tile) => {
      if (!tile.waits) return;
      styleJson(style, (index) => tile.properties[index], tile.properties.length);
      if (reshaped) this.roofsOf(tile);
    });
  }

  private sendLink(engine: Engine, id: number): void {
    const n = this.network;
    // A network removed (or not created) links to nothing
    const network = n && n.layer.id >= 0 ? n.layer.id : undefined;

    engine.linkExtrusionNetwork(id, network, n?.max ?? 0);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addExtrusions();

    return this.withSettings(engine, id, () => {
      this.checkStyle(engine, this.style);
      engine.setFacades(id, this.style.facades);
      this.tiles.forEach((tile) => {
        if (!tile.waits) this.prepareTile(tile)(engine, id);
      });
      this.sendWaiting(engine, id);
      // A network or a raster created before (on a new engine, the map relinks once every layer is there)
      if (!this.network || this.network.layer.id >= 0) this.sendLink(engine, id);
      sendDrape(engine, id, this.drape);
    });
  }

  /** @internal On a new engine, the network and the raster may come after the buildings: linked once all are there */
  override relink(engine: Engine): void {
    if (this.network) this.sendLink(engine, this.id);
    sendDrape(engine, this.id, this.drape);
  }
}
