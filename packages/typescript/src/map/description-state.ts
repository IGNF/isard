/**
 * A map's description as it was given (`GeoMap.create`, `map.add`, `map.load`, `map.setSpec`), what `map.toSpec`
 * gives back, and the map brought from it to another description: the scene's settings changed, the camera moved, the
 * controls replaced where they changed, each layer kept, restyled, given its new data, or made anew, the layers gone
 * removed, the new ones added, all in the description's order. What changed is found by the map module
 * (`descriptionChanges`, isard_map's `map::description`); here, only its application to the map.
 */

import { applyLayerChange, type BoundLayerSpec, layerChange } from '../bind/layers.ts';
import { IGN_PRESETS } from '../cartography/geoplateforme.ts';
import { VectorTiles } from '../cartography/vectortiles.ts';
import { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import type { MapDescription } from '../types.api.ts';
import type { GeoMapOptions } from '../types.ts';
import { type ControlSpec, controlOf } from '../ui/control-spec.ts';
import type { Control } from '../ui/controls.ts';
import { isPlain, sameJson } from '../util/same.ts';
import { type DescribedLayer, type Downloads, downloaded, type Loaded, loadSpec } from './layer-spec.ts';
import { descriptionChanges } from './module.api.ts';

/** The scene's settings: the description's keys other than its camera, its layers and its controls */
type Scene = Omit<MapDescription, 'layers' | 'controls' | 'center' | 'zoom' | 'pitch' | 'bearing'>;

/** A described layer on the map, and what it was added as */
interface Entry {
  spec: DescribedLayer;
  loaded: Loaded;
}

/** The layers read from a file or a server: made anew whatever changed */
const LOADED_TYPES: ReadonlySet<string> = new Set(['pmtiles', 'mbtiles', 'geopackage', 'nitf', 'photo']);

/** A description with its preset's settings under its own */
const expanded = <T extends Pick<GeoMapOptions, 'preset'>>(spec: T): T =>
  spec.preset ? { ...IGN_PRESETS[spec.preset], ...spec } : spec;

/** The layers a loaded description gives */
const layersOf = (loaded: Loaded): Layer[] => {
  if (Array.isArray(loaded)) return loaded;

  return loaded instanceof Layer ? [loaded] : [];
};

/** Whether what a description gave is still on the map */
const stillThere = (map: GeoMap, loaded: Loaded): boolean =>
  loaded instanceof VectorTiles || layersOf(loaded).some((layer) => map.hasLayer(layer));

/** Takes what a description gave off the map */
const removeLoaded = (loaded: Loaded): void => {
  if (loaded instanceof VectorTiles) loaded.remove();
  layersOf(loaded)
    .filter((layer) => !layer.removed)
    .forEach((layer) => {
      layer.remove();
    });
};

/** The scene's settings that changed: their setters called with the new value, or the default the map was made with */
const applyScene = (map: GeoMap, keys: readonly string[], next: Scene): void => {
  const changed = (key: keyof Scene) => keys.includes(key);

  if (changed('body')) throw new Error('isard: a map keeps its body (the Earth, the Moon…): make another map');
  if (changed('basemap') || changed('hillshade')) {
    map.setBasemap(next.basemap ?? ((next.body ?? 'earth') === 'earth' ? 'osm-positron' : 'none'), next.hillshade ?? 0);
  }
  if (changed('projection')) map.setProjection(next.projection ?? 'globe');
  if (changed('terrain')) map.setTerrain(next.terrain ?? false);
  if (changed('atmosphere')) map.setAtmosphere(next.atmosphere);
  if (changed('sky')) map.setSky(next.sky ?? true);
  if (changed('background')) map.setBackground(next.background ?? '#f2f2f0');
  if (changed('sun')) map.setSun(next.sun);
  if (changed('quality') && next.quality !== undefined) map.setQuality(next.quality);
  if (changed('loading')) map.setLoading(next.loading ?? 'immediate');
  if (changed('targetFrameRate')) map.setTargetFrameRate(next.targetFrameRate);
  if (changed('minZoom')) map.setMinZoom(next.minZoom ?? 0);
  if (changed('maxZoom')) map.setMaxZoom(next.maxZoom ?? 22);
  if (changed('maxPitch')) map.setMaxPitch(next.maxPitch ?? 70);
  if (changed('collisions')) map.setCollisions(next.collisions ?? { ground: true, buildings: false, clearance: 2 });
  if (changed('orthographic')) map.setOrthographic(next.orthographic ?? false);
};

/** The scene's settings of a description */
const sceneOf = (spec: MapDescription): Scene => {
  const { layers, controls, center, zoom, pitch, bearing, ...scene } = spec;

  return scene;
};

export class DescriptionState {
  private scene: Scene = {};
  /** The objects a description holds that JSON cannot (functions, typed arrays, a layer's data), each its number */
  private identities = new WeakMap<object, number>();
  private count = 0;
  private entries: Entry[] = [];
  private controls: { spec: ControlSpec; control: Control }[] = [];
  /** The credits the map placed by itself (`attributionControl`): left to a described one */
  private defaultCredits: Control | undefined;

  constructor(private readonly map: GeoMap) {}

  /** The options the map was made with, its credits placed by itself, its described controls */
  started(options: GeoMapOptions, credits: Control | undefined, controls: { spec: ControlSpec; control: Control }[]) {
    this.scene = sceneOf(expanded(options));
    this.defaultCredits = credits;
    this.controls = controls;
  }

  /** A layer added from its description, last */
  added(spec: DescribedLayer, loaded: Loaded): void {
    this.entries.push({ spec, loaded });
  }

  /** The description as given, the camera as it stands (to the centimetre, the thousandth of a level, of a degree),
   * the layers still on the map */
  toSpec(): MapDescription {
    const camera = this.map.getCamera();
    const round = (value: number, digits: number) => Number(value.toFixed(digits));
    const center: [number, number] = [round(camera.center[0], 7), round(camera.center[1], 7)];
    const zoom = round(camera.zoom, 3);
    const pitch = round(camera.pitch, 3);
    const bearing = round(camera.bearing, 3);

    this.entries = this.entries.filter((e) => stillThere(this.map, e.loaded));

    return {
      ...this.scene,
      center,
      zoom,
      pitch,
      bearing,
      layers: this.entries.map((e) => e.spec),
      controls: this.controls.map((c) => c.spec),
    };
  }

  /** The map brought to another description, only what changed applied; resolves once its layers are there */
  async setSpec(given: MapDescription): Promise<void> {
    const next = expanded(given);
    const scene = sceneOf(next);
    const entries = this.entries.filter((e) => stillThere(this.map, e.loaded));
    const previous: MapDescription = {
      ...this.scene,
      layers: entries.map((e) => e.spec),
      controls: this.controls.map((c) => c.spec),
    };
    const changes = descriptionChanges(this.json(previous), this.json(next), JSON.stringify(this.map.getCamera()));

    applyScene(this.map, changes.scene, scene);
    this.scene = scene;
    if (changes.camera.length > 0) {
      this.map.setCamera(Object.fromEntries(changes.camera.map((key) => [key, next[key]])));
    }
    if (changes.controls) this.setControls(next.controls ?? []);

    // A file read by several layers downloaded once
    const downloads: Downloads = new Map();
    const layers = await Promise.all(
      (next.layers ?? []).map(async (spec, i): Promise<Entry> => {
        const old = entries[changes.previous[i] ?? -1];

        if (old && changes.same[i]) return { spec, loaded: old.loaded };

        return { spec, loaded: await this.layer(old, spec, downloads) };
      }),
    );

    changes.removed.forEach((i) => {
      const gone = entries[i];

      if (gone) removeLoaded(gone.loaded);
    });
    this.entries = layers;
    // From the top down, each under the one above it
    layers
      .flatMap((e) => layersOf(e.loaded))
      .reduceRight<Layer | undefined>((above, layer) => {
        if (above) layer.moveBefore(above);

        return layer;
      }, undefined);
  }

  /** A description as JSON text for the map module: what JSON cannot hold, and a layer's data given as an object, as
   * `{ "$identity": n }`, the same `n` for the same object (an object is the same as itself, as `sameJson` says) */
  private json(description: MapDescription): string {
    const identity = (object: object) => {
      const known = this.identities.get(object);

      if (known !== undefined) return { $identity: known };

      this.count += 1;
      this.identities.set(object, this.count);

      return { $identity: this.count };
    };
    const plain = (value: unknown): unknown => {
      if (typeof value === 'function') return identity(value);
      if (Array.isArray(value)) return value.map(plain);
      if (typeof value !== 'object' || value === null) return value;
      if (!isPlain(value)) return identity(value);

      return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, plain(inner)]));
    };
    // A layer's data are compared once its layer changed (`layerChange`): here by identity, not read through
    const layers = (description.layers ?? []).map((layer) =>
      'data' in layer && typeof layer.data === 'object' && layer.data !== null
        ? { ...layer, data: identity(layer.data) }
        : layer,
    );

    return JSON.stringify(plain({ ...description, layers }));
  }

  /** The controls replaced */
  private setControls(specs: readonly ControlSpec[]): void {
    this.controls.forEach(({ control }) => {
      this.map.removeControl(control);
    });
    // A described credits' control takes the place of the map's own
    if (this.defaultCredits && specs.some((spec) => spec.type === 'attribution')) {
      this.map.removeControl(this.defaultCredits);
      this.defaultCredits = undefined;
    }
    this.controls = specs.map((spec) => {
      const { control, position } = controlOf(spec);

      this.map.addControl(control, position);

      return { spec, control };
    });
  }

  /** A layer brought to its new description: kept, changed, or made anew */
  private async layer(old: Entry | undefined, spec: DescribedLayer, downloads: Downloads): Promise<Loaded> {
    if (!old) return loadSpec(this.map, spec, downloads);

    const layer = old.loaded;
    if (LOADED_TYPES.has(spec.type) || !(layer instanceof Layer)) {
      removeLoaded(layer);

      return loadSpec(this.map, spec, downloads);
    }

    // The descriptions as isard/bind compares them: a data URL is a value like another, downloaded when it changed
    const change = layerChange(old.spec as BoundLayerSpec, spec as BoundLayerSpec, sameJson);

    if (!change) return layer;
    if (change.rebuild) {
      layer.remove();

      return loadSpec(this.map, spec, downloads);
    }
    if (typeof change.own.data === 'string') change.own.data = await downloaded(change.own.data, downloads);
    applyLayerChange(layer, spec as BoundLayerSpec, change);

    return layer;
  }
}
