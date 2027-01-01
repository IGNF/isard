/**
 * `<isard-map>`: the map as a custom element, for the pages and frameworks without a binding of their own (plain HTML,
 * Angular, Vue, Svelte). Registered by `defineIsardMap()`; the map created once the element is in the page, destroyed
 * once it leaves it (not when it only moves). Its simple options are attributes (`center="2.35,48.85"`, `zoom`,
 * `basemap`, `terrain`…), the others `options` set before; the map itself is `map` (`ready` resolves with it) for the
 * whole API; its events are DOM events, `isard-<event>` (`isard-load`, `isard-moveend`, `isard-click`…).
 */

import { ATTRIBUTES, EVENTS } from './generated/element.ts';
import type { Camera } from './generated/wasm/isard_webgpu.js';
import { errorEvent } from './map/failures.ts';
import { isLiveOption, LIVE_OPTIONS } from './map/live-options.ts';
import { addStyle } from './map/style-sheet.ts';
import { GeoMap } from './map.ts';
import type { CameraTarget, GeoMapOptions, LonLat, MapEvents } from './types.ts';

type Attribute = keyof typeof ATTRIBUTES;

const isAttribute = (name: string): name is Attribute => name in ATTRIBUTES;

/** An attribute's value as its option takes it (`ATTRIBUTES`' `read`); undefined when absent or not readable */
const attributeValue = (name: Attribute, text: string | null): unknown => {
  if (text === null) return undefined;

  const { read } = ATTRIBUTES[name];

  if (read === 'number') {
    const n = Number(text);

    return text.trim() !== '' && Number.isFinite(n) ? n : undefined;
  }
  if (read === 'position') {
    const [lon, lat] = text.split(',').map(Number);

    return lon !== undefined && lat !== undefined && Number.isFinite(lon) && Number.isFinite(lat)
      ? ([lon, lat] satisfies LonLat)
      : undefined;
  }
  // On (present, empty or "true"), off ("false"), or a name (the relief: "ign")
  if (read === 'flag') {
    if (text === '' || text === 'true') return true;

    return text === 'false' ? false : text;
  }

  return text;
};

/** One of the map's events, which the element tells as `isard-<name>` */
const isMapEvent = (name: string): name is keyof MapEvents => EVENTS.some((event) => event === name);

/** The map's event a DOM event of the element tells (`isard-<name>`), if it is one */
const mapEventOf = (type: string): keyof MapEvents | undefined => {
  const name = type.replace(/^isard-/, '');

  return type.startsWith('isard-') && isMapEvent(name) ? name : undefined;
};

/** A listener of the page, as the DOM tells it from another: the function and whether it captures */
interface Listening {
  listener: unknown;
  capture: boolean;
  once: boolean;
}

/** The element's DOM events and their `detail`. `isard-error` also tells a map that could not be created (the element's
 * `map` is then undefined), its `detail` the same as the map's `error` event */
export type IsardMapEventMap = {
  [K in keyof MapEvents as `isard-${K}`]: CustomEvent<MapEvents[K]>;
} & {
  'isard-load': CustomEvent<GeoMap>;
};

/** A custom element extends HTMLElement, which is not there outside a browser (a server rendering the page) */
const Base: typeof HTMLElement =
  typeof HTMLElement === 'undefined' ? (class {} as unknown as typeof HTMLElement) : HTMLElement;

/** The element's own style, put in the page once by `defineIsardMap`: a block that takes its size from the page
 * (give it a height), under any rule of the page (`:where`, no specificity) */
const style = (tag: string) => `:where(${tag}) { display: block; position: relative; }`;

/** What a listener is given with: options, or `capture` alone; null as none, as the DOM takes it */
const optionsOf = (options: boolean | AddEventListenerOptions | null | undefined): AddEventListenerOptions =>
  typeof options === 'boolean' ? { capture: options } : (options ?? {});

/** A promise and its ends: `ready`, made again for each map */
const deferred = () => {
  let resolve: (map: GeoMap) => void = () => undefined;
  let reject: (error: unknown) => void = () => undefined;
  const promise = new Promise<GeoMap>((ok, ko) => {
    resolve = ok;
    reject = ko;
  });

  // A map that fails is told by `isard-error`, not by an unhandled rejection
  promise.catch(() => undefined);

  return { promise, resolve, reject };
};

export class IsardMapElement extends Base {
  static readonly observedAttributes = Object.keys(ATTRIBUTES);

  #options: GeoMapOptions = {};
  #map: GeoMap | undefined;
  #creating = false;
  /** The map's events the page listens to, and only those (`hoverfeature` picks at every move): its listeners of each,
   * and what stops the map's own */
  readonly #listened = new Map<keyof MapEvents, { listeners: Listening[]; off: () => void }>();
  #ready = deferred();
  /** The last map could not be made: `ready` is the next one's once its creation starts */
  #failed = false;
  /** What changed while the map was made, given to it once there */
  #late: { attributes: Set<Attribute>; camera: CameraTarget } = { attributes: new Set(), camera: {} };

  constructor() {
    super();
    // Set on the element before it was upgraded (before `defineIsardMap`): its own properties, hiding the class's
    // accessors, taken through them
    (['options', 'camera'] as const).forEach((name) => {
      if (!Object.hasOwn(this, name)) return;

      const value: unknown = Reflect.get(this, name);

      Reflect.deleteProperty(this, name);
      Reflect.set(this, name, value);
    });
  }

  /** Options read at creation, under those of the attributes: what an attribute cannot say (`sun`, `atmosphere`, the
   * URLs…). Set before the map is created: in the task the element enters the page, or before */
  get options(): GeoMapOptions {
    return this.#options;
  }

  set options(options: GeoMapOptions) {
    this.#options = options;
  }

  /** The map, once created (`isard-load`); undefined before and once the element has left the page */
  get map(): GeoMap | undefined {
    return this.#map;
  }

  /** Resolves with the map once created; rejected if its creation fails */
  get ready(): Promise<GeoMap> {
    return this.#ready.promise;
  }

  /** The camera; set, it moves the map there (the parts given), or is the camera at creation */
  get camera(): Camera | undefined {
    return this.#map?.getCamera();
  }

  set camera(camera: CameraTarget) {
    if (this.#map) this.#map.setCamera(camera);
    else {
      this.#options = { ...this.#options, ...camera };
      this.#late.camera = { ...this.#late.camera, ...camera };
    }
  }

  connectedCallback(): void {
    if (this.#map || this.#creating) return;
    this.#creating = true;
    if (this.#failed) {
      this.#ready = deferred();
      this.#failed = false;
    }
    // Once the task that put it in the page is done: the options set after it (a framework's bindings, a script after
    // `defineIsardMap`) are taken
    queueMicrotask(() => this.#create());
  }

  #create(): void {
    if (!this.isConnected) {
      this.#creating = false;

      return;
    }

    this.#late = { attributes: new Set(), camera: {} };
    GeoMap.create(this, { ...this.#options, ...this.#attributeOptions() }).then(
      (map) => {
        this.#creating = false;
        // Left the page meanwhile
        if (!this.isConnected) {
          map.destroy();

          return;
        }

        this.#map = map;
        this.#listened.forEach((_, event) => {
          this.#listen(event);
        });
        this.#late.attributes.forEach((name) => {
          this.#applyAttribute(map, name);
        });
        if (Object.keys(this.#late.camera).length > 0) map.setCamera(this.#late.camera);
        this.#ready.resolve(map);
        this.dispatchEvent(new CustomEvent('isard-load', { detail: map }));
      },
      (error: unknown) => {
        this.#creating = false;
        this.#failed = true;
        this.#ready.reject(error);
        if (!this.dispatchEvent(new CustomEvent('isard-error', { detail: errorEvent(error), cancelable: true })))
          return;
        console.error(error);
      },
    );
  }

  disconnectedCallback(): void {
    // Moved in the page (removed, then inserted in the same task): the map stays
    queueMicrotask(() => {
      if (this.isConnected || !this.#map) return;
      this.#listened.forEach(({ off }) => {
        off();
      });
      this.#map.destroy();
      this.#map = undefined;
      // Back in the page, a new map
      this.#ready = deferred();
    });
  }

  attributeChangedCallback(name: string, before: string | null, after: string | null): void {
    if (before === after || !isAttribute(name)) return;
    if (this.#map) this.#applyAttribute(this.#map, name);
    else this.#late.attributes.add(name);
  }

  /** The value of an attribute now, given to the map */
  #applyAttribute(map: GeoMap, name: Attribute): void {
    const { option, camera } = ATTRIBUTES[name];
    const value = attributeValue(name, this.getAttribute(name));

    if (camera) {
      if (value !== undefined) map.setCamera({ [option]: value });

      return;
    }
    if (isLiveOption(option)) LIVE_OPTIONS[option]?.(map, { ...this.#attributeOptions(), [option]: value });
  }

  /** Listens to the map's event `type` once the page listens to `isard-<type>` */
  override addEventListener<K extends keyof IsardMapEventMap>(
    type: K,
    listener: (this: IsardMapElement, event: IsardMapEventMap[K]) => void,
    options?: boolean | AddEventListenerOptions,
  ): void;
  override addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void;
  override addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject | ((event: Event) => void),
    options?: boolean | AddEventListenerOptions,
  ): void {
    super.addEventListener(type, listener as EventListenerOrEventListenerObject, options);

    const event = mapEventOf(type);
    const { capture = false, once = false, signal } = optionsOf(options);

    if (!event || signal?.aborted) return;

    const listened = this.#listened.get(event);

    // The same listener again: told once, as the DOM's
    if (listened?.listeners.some((l) => l.listener === listener && l.capture === capture)) return;

    const listening = { listener, capture, once };

    // This registration alone: the same listener may have been removed, then given again without the signal
    signal?.addEventListener('abort', () => this.#forget(event, (l) => l === listening));
    // Listened to already, its list empty while its last listener, a `once` one, is told
    if (listened) {
      listened.listeners.push(listening);

      return;
    }
    this.#listened.set(event, { listeners: [listening], off: () => undefined });
    this.#listen(event);
  }

  /** Stops listening to the map's event once the page no longer listens to it */
  override removeEventListener<K extends keyof IsardMapEventMap>(
    type: K,
    listener: (this: IsardMapElement, event: IsardMapEventMap[K]) => void,
    options?: boolean | EventListenerOptions,
  ): void;
  override removeEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | EventListenerOptions,
  ): void;
  override removeEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject | ((event: Event) => void),
    options?: boolean | EventListenerOptions,
  ): void {
    super.removeEventListener(type, listener as EventListenerOrEventListenerObject, options);

    const event = mapEventOf(type);
    const { capture = false } = optionsOf(options);

    if (event) this.#forget(event, (l) => l.listener === listener && l.capture === capture);
  }

  /** Forgets the page's listeners of `type` that `gone` says, the map's own with the last */
  #forget(type: keyof MapEvents, gone: (listening: Listening) => boolean): void {
    const listened = this.#listened.get(type);

    if (!listened) return;
    listened.listeners = listened.listeners.filter((l) => !gone(l));
    if (listened.listeners.length > 0) return;
    listened.off();
    this.#listened.delete(type);
  }

  /** The map's event `type` told as `isard-<type>`, if the map is there */
  #listen(type: keyof MapEvents): void {
    const listened = this.#listened.get(type);

    if (!this.#map || !listened) return;
    listened.off = this.#map.on(type, (detail) => {
      // Those listening once leave before they are told, as the DOM's: one added meanwhile waits for the next event
      listened.listeners = listened.listeners.filter((l) => !l.once);
      this.dispatchEvent(new CustomEvent(`isard-${type}`, { detail }));
      // The map's own let go of if nobody is left
      this.#forget(type, () => false);
    });
  }

  /** The options the attributes give */
  #attributeOptions(): GeoMapOptions {
    // Each value read as its option takes it (`attributeValue`)
    return Object.fromEntries(
      Object.keys(ATTRIBUTES)
        .filter(isAttribute)
        .map((name) => [ATTRIBUTES[name].option, attributeValue(name, this.getAttribute(name))] as const)
        .filter(([, value]) => value !== undefined),
    ) as GeoMapOptions;
  }
}

/** Registers the element as `tag` (default `isard-map`), once, and puts its style in the page; returns its class. A
 * class registers under one tag only */
export const defineIsardMap = (tag = 'isard-map'): typeof IsardMapElement => {
  if (customElements.get(tag)) return IsardMapElement;
  customElements.define(tag, IsardMapElement);

  addStyle(document, `element:${tag}`, style(tag));

  return IsardMapElement;
};

declare global {
  interface HTMLElementTagNameMap {
    'isard-map': IsardMapElement;
  }
}
