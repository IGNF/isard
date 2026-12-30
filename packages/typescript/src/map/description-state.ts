/**
 * A map's description as it was given (`GeoMap.create`, `map.add`, `map.load`, `map.setSpec`), what `map.toSpec`
 * gives back, and the map brought from it to another description: the scene's settings changed, the camera moved, the
 * controls replaced where they changed, each layer kept, restyled, given its new data, or made anew, the layers gone
 * removed, the new ones added, all in the description's order.
 */

import { applyLayerChange, type BoundLayerSpec, type LayerChange, layerChange } from '../bind/layers.ts';
import { withPreset } from '../cartography/geoplateforme.ts';
import { VectorTiles } from '../cartography/vectortiles.ts';
import { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import { collisionSettings, DEFAULTS, defaultBackground, defaultBasemap } from '../settings.ts';
import type { MapDescription } from '../types.api.ts';
import type { GeoMapOptions } from '../types.ts';
import { sameJson } from '../util/same.ts';
import type { Control } from './control.ts';
import { type ControlSpec, type DescribedControl, makeControls, widgetsModule } from './described-controls.ts';
import { type DescribedLayer, type Downloads, dataUrl, downloaded, type Loaded, loadSpec } from './layer-spec.ts';

/** The camera's settings of a description */
const CAMERA = ['center', 'zoom', 'pitch', 'bearing'] as const;

/** The scene's settings: the description's other keys */
type Scene = Omit<MapDescription, 'layers' | 'controls' | (typeof CAMERA)[number]>;

/** A described layer on the map, and what it was added as */
interface Entry {
  /** How many descriptions the map had been given (`setSpec`) when it was added: those after it alone may remove it */
  given: number;
  spec: DescribedLayer;
  loaded: Loaded;
}

/** The layers read from a file or a server: made anew whatever changed */
const LOADED_TYPES: ReadonlySet<string> = new Set(['pmtiles', 'mbtiles', 'geopackage', 'nitf', 'photo']);

/** How a description finds a layer again: its `id`, else its place among those of its type */
const keysOf = (specs: readonly DescribedLayer[]): string[] => {
  const counts = new Map<string, number>();

  return specs.map((spec) => {
    if (spec.id !== undefined) return `id:${spec.id}`;

    const n = counts.get(spec.type) ?? 0;

    counts.set(spec.type, n + 1);

    return `${spec.type}:${n}`;
  });
};

/** A layer of the next description: the one it is on the map now, if any, and what brings it there (undefined: kept as
 * it is) */
interface Step {
  spec: DescribedLayer;
  old: Entry | undefined;
  change: LayerChange | undefined;
}

/** What brings `old` to its new description: nothing, a change, or a layer made anew */
const stepOf = (old: Entry | undefined, spec: DescribedLayer): Step => {
  if (old && sameJson(old.spec, spec)) return { spec, old, change: undefined };
  if (!old || LOADED_TYPES.has(spec.type) || !(old.loaded instanceof Layer))
    return { spec, old, change: { rebuild: true } };

  // The descriptions as isard/bind compares them: a data URL is a value like another, downloaded when it changed
  return { spec, old, change: layerChange(old.spec as BoundLayerSpec, spec as BoundLayerSpec, sameJson) };
};

/** The GeoJSON file a step reads before it touches the map, if any */
const urlOf = ({ spec, change }: Step): string | undefined => {
  if (!change) return undefined;
  if (change.rebuild) return dataUrl(spec);

  return typeof change.own.data === 'string' ? change.own.data : undefined;
};

/** The layers a loaded description gives; of vector tiles, those they draw (their labels stay above) */
const layersOf = (loaded: Loaded): Layer[] => {
  if (Array.isArray(loaded)) return loaded;
  if (loaded instanceof VectorTiles) return loaded.vectorLayers;

  return loaded instanceof Layer ? [loaded] : [];
};

/** Whether what a description gave is still on the map */
const stillThere = (map: GeoMap, loaded: Loaded): boolean =>
  loaded instanceof VectorTiles ? !loaded.removed : layersOf(loaded).some((layer) => map.hasLayer(layer));

/** Takes what a description gave off the map */
const removeLoaded = (loaded: Loaded): void => {
  if (loaded instanceof VectorTiles) {
    loaded.remove();

    return;
  }
  layersOf(loaded)
    .filter((layer) => !layer.removed)
    .forEach((layer) => {
      layer.remove();
    });
};

/** A scene's setting changed: its setter called with the new value, or the default it was made with */
const applyScene = (map: GeoMap, prev: Scene, next: Scene): void => {
  const changed = (key: keyof Scene) => !sameJson(prev[key], next[key]);

  const earth = (next.body ?? 'earth') === 'earth';

  if (changed('body')) throw new Error('isard: a map keeps its body (the Earth, the Moon…): make another map');
  if (changed('basemap') || changed('hillshade')) {
    map.setBasemap(next.basemap ?? defaultBasemap(earth), next.hillshade ?? 0);
  }
  if (changed('projection')) map.setProjection(next.projection ?? DEFAULTS.projection);
  if (changed('terrain')) map.setTerrain(next.terrain ?? false);
  if (changed('atmosphere')) map.setAtmosphere(next.atmosphere);
  if (changed('sky')) map.setSky(next.sky ?? true);
  if (changed('background')) map.setBackground(next.background ?? defaultBackground(earth));
  if (changed('sun')) map.setSun(next.sun);
  if (changed('quality')) map.setQuality(next.quality ?? 'high');
  if (changed('loading')) map.setLoading(next.loading ?? DEFAULTS.loading);
  if (changed('targetFrameRate')) map.setTargetFrameRate(next.targetFrameRate);
  if (changed('minZoom')) map.setMinZoom(next.minZoom ?? DEFAULTS.minZoom);
  if (changed('maxZoom')) map.setMaxZoom(next.maxZoom ?? DEFAULTS.maxZoom);
  if (changed('maxPitch')) map.setMaxPitch(next.maxPitch ?? DEFAULTS.maxPitch);
  if (changed('collisions')) map.setCollisions(collisionSettings(next.collisions));
  if (changed('orthographic')) map.setOrthographic(next.orthographic ?? false);
};

/** The scene's settings of a description */
const sceneOf = (spec: MapDescription): Scene => {
  const { layers, controls, center, zoom, pitch, bearing, ...scene } = spec;

  return scene;
};

export class DescriptionState {
  private scene: Scene = {};
  private entries: Entry[] = [];
  /** The descriptions given so far (`setSpec`) */
  private given = 0;
  /** The descriptions' layers brought to the map one description after the other, the last given last */
  private layering: Promise<void> = Promise.resolve();
  /** The controls on the map */
  private controls: DescribedControl[] = [];
  /** Those of the last description, on the map once `isard/ui` is loaded */
  private describedControls: readonly ControlSpec[] = [];
  /** The last placing of controls: of which description, and its end */
  private placing: { specs: readonly ControlSpec[]; done: Promise<void> } = { specs: [], done: Promise.resolve() };
  /** The credits the map placed by itself (`attributionControl`): left to a described one */
  private defaultCredits: Control | undefined;

  constructor(private readonly map: GeoMap) {}

  /** The options the map was made with, its credits placed by itself, its described controls */
  started(options: GeoMapOptions, credits: Control | undefined, controls: DescribedControl[]) {
    this.scene = sceneOf(withPreset(options));
    this.defaultCredits = credits;
    this.controls = controls;
    this.describedControls = controls.map((c) => c.spec);
  }

  /** A layer added from its description, last */
  added(spec: DescribedLayer, loaded: Loaded): void {
    this.entries.push({ given: this.given, spec, loaded });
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
      controls: [...this.describedControls],
    };
  }

  /** The map brought to another description, only what changed applied: its scene at once, its layers after those of the
   * descriptions given before; resolves once they are there. A layer that cannot be read rejects, the layers left as
   * they were; a control that cannot be made rejects too, the controls left as they were, once the layers are done */
  async setSpec(given: MapDescription): Promise<void> {
    const next = withPreset(given);
    const scene = sceneOf(next);

    applyScene(this.map, this.scene, scene);
    this.scene = scene;
    this.moveCamera(next);

    this.given += 1;

    const { given: turn } = this;
    const placed = this.setControls(next.controls ?? []);
    const brought = this.layering.then(() => this.setLayers(next.layers ?? [], turn));

    // A failure is this call's: the next description is brought all the same
    this.layering = brought.catch(() => undefined);

    // Both are over when the call is, failed or not
    const failures = (await Promise.allSettled([brought, placed])).flatMap((result) =>
      result.status === 'rejected' ? [result.reason] : [],
    );

    if (failures.length > 1) throw new AggregateError(failures, failures.map(String).join('; '));
    if (failures.length > 0) throw failures[0];
  }

  private moveCamera(next: MapDescription): void {
    const now = this.map.getCamera();
    const moved = Object.fromEntries(
      CAMERA.filter((key) => next[key] !== undefined && !sameJson(next[key], now[key])).map((key) => [key, next[key]]),
    );

    if (Object.keys(moved).length > 0) this.map.setCamera(moved);
  }

  /** The controls replaced when their description changed; the same description given again waits for the first one's
   * placing, and fails with it */
  private setControls(given: readonly ControlSpec[]): Promise<void> {
    if (sameJson(this.describedControls, given)) {
      return this.placing.specs === this.describedControls ? this.placing.done : Promise.resolve();
    }

    // A copy: which description is the last one is told by its array, one an application may give twice
    const specs = [...given];

    this.describedControls = specs;
    this.placing = { specs, done: this.replaceControls(specs) };

    return this.placing.done;
  }

  /** At once if there are no controls or `isard/ui`, which makes them, is loaded; else once it is, those of a
   * description given meanwhile taking their place */
  private async replaceControls(specs: readonly ControlSpec[]): Promise<void> {
    try {
      const widgets = specs.length > 0 ? (widgetsModule.loaded ?? (await widgetsModule.load())) : undefined;

      if (this.describedControls === specs) this.placeControls(makeControls(widgets, specs));
    } catch (error) {
      // The description is of those on the map: the refused one, given again, is tried again
      if (this.describedControls === specs) this.describedControls = this.controls.map((c) => c.spec);
      throw error;
    }
  }

  /** Puts these controls in the place of those of the description before */
  private placeControls(controls: DescribedControl[]): void {
    this.controls.forEach(({ control }) => {
      this.map.removeControl(control);
    });
    // A described credits' control takes the place of the map's own
    if (this.defaultCredits && controls.some(({ spec }) => spec.type === 'attribution')) {
      this.map.removeControl(this.defaultCredits);
      this.defaultCredits = undefined;
    }
    this.controls = [];
    controls.forEach((described) => {
      this.map.addControl(described.control, described.position);
      this.controls.push(described);
    });
  }

  /** Each layer kept, changed or made anew, the others removed, the new added; then all in the description's order. What
   * they read is downloaded first, and the layers made anew are there before the old ones go: a file that cannot be read
   * leaves the map as it was */
  private async setLayers(specs: readonly DescribedLayer[], given: number): Promise<void> {
    const before = this.entries.filter((e) => e.given < given && stillThere(this.map, e.loaded));
    const keys = keysOf(before.map((e) => e.spec));
    const known = new Map(before.map((e, i) => [keys[i], e]));
    const steps = keysOf(specs).map((key, i) => {
      const old = known.get(key);

      known.delete(key);

      return stepOf(old, specs[i] as DescribedLayer);
    });
    // A file read by several layers downloaded once
    const downloads: Downloads = new Map();

    await Promise.all(steps.map(urlOf).map((url) => url !== undefined && downloaded(url, downloads)));

    const made = await this.makeAnew(steps, downloads);
    const entries = await Promise.all(
      steps.map(async (step): Promise<Entry> => {
        const { spec, old, change } = step;
        const anew = made.get(step);

        if (anew || !old) return { given, spec, loaded: anew ?? [] };
        if (change && !change.rebuild && old.loaded instanceof Layer) {
          const url = urlOf(step);

          if (url !== undefined) change.own.data = await downloaded(url, downloads);
          applyLayerChange(old.loaded, spec as BoundLayerSpec, change);
        }

        return { given, spec, loaded: old.loaded };
      }),
    );
    const kept = new Set(entries.map((e) => e.loaded));

    before
      .filter((e) => !kept.has(e.loaded))
      .forEach((e) => {
        removeLoaded(e.loaded);
      });
    // Those the application added meanwhile stay, above the description's
    this.entries = [...entries, ...this.entries.filter((e) => !before.includes(e) && stillThere(this.map, e.loaded))];
    this.map.arrangeLayers(this.entries.flatMap((e) => layersOf(e.loaded)));
  }

  /** The layers of the steps that make one, added; all taken off again if one fails */
  private async makeAnew(steps: readonly Step[], downloads: Downloads): Promise<Map<Step, Loaded>> {
    const anew = steps.filter(({ change }) => change?.rebuild);
    const results = await Promise.allSettled(anew.map(({ spec }) => loadSpec(this.map, spec, downloads)));
    const failure = results.find((result) => result.status === 'rejected');

    if (failure) {
      results.forEach((result) => {
        if (result.status === 'fulfilled') removeLoaded(result.value);
      });
      throw failure.reason;
    }

    return new Map(
      results.flatMap((result, i): [Step, Loaded][] =>
        result.status === 'fulfilled' ? [[anew[i] as Step, result.value]] : [],
      ),
    );
  }
}
