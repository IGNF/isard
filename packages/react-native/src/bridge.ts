/**
 * The app's side of the map's page, the same in the WebView (React Native) and in the iframe (the web): the messages
 * kept until the page has loaded, the map's options sent once it has (again if the page loads again), the layers sent
 * when they change, the calls answered as promises, what the page tells passed to the component's callbacks.
 */
import { type ForwardedRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { IsardApi, type IsardObject } from './api.ts';
import {
  type CallName,
  type MapCalls,
  type MapCamera,
  type MapClick,
  type MapLayer,
  type MapOptions,
  readToApp,
  type ToPage,
} from './protocol.ts';

/** The component's props but its style, the same for the WebView and the iframe */
export interface MapViewProps {
  /** The map's options at its creation, as `GeoMap.create` takes them (plain data); read when the page loads */
  options?: MapOptions;
  /** The map's layers, the last on top: `map.add`'s options with an id; set again when they change */
  layers?: MapLayer[];
  /** Where the page loads isard from (`dist/index.js`, its engines and workers next to it): its npm package on
   * jsDelivr by default, or a copy of yours */
  isardUrl?: string;
  /** The map is there, its first layers added: `view` is the component's handle (what its ref gives), for the calls
   * made once the map is there (layers added by isard's API, data read in the page); called again if the page loads
   * again (the WebView's process restarted), the map made anew */
  onReady?: (view: IsardMapViewHandle) => void;
  /** A click (a tap) on the map: where, and the feature there of the app's layers */
  onClick?: (click: MapClick) => void;
  /** The camera stopped */
  onMoveEnd?: (camera: MapCamera) => void;
  /** Something failed in the page (the map could not be made, a layer refused) */
  onError?: (message: string) => void;
}

/** What the component's ref gives: the map's camera, and what is drawn under a point */
export interface IsardMapViewHandle {
  setCamera(camera: Partial<MapCamera>): Promise<void>;
  /** An animated move, in `duration` milliseconds (600 by default) */
  easeTo(camera: Partial<MapCamera>, duration?: number): Promise<void>;
  /** A flight, zooming out on its way */
  flyTo(camera: Partial<MapCamera>, duration?: number): Promise<void>;
  getCamera(): Promise<MapCamera>;
  /** What is drawn under a point of the view (a roof, a mesh, the ground): its position and height above the relief */
  pickSurface(point: [x: number, y: number]): Promise<{ lonLat: [number, number]; height: number } | undefined>;
  /** isard's map itself (`GeoMap`), its whole API: `api.vectorTiles({ style })` gives the handle of what it gives (see
   * `api.ts`) */
  readonly api: IsardObject;
  /** One of isard's classes made in the page: `make('Marker', { draggable: true })` */
  make(name: string, ...args: unknown[]): IsardObject;
  /** An entry point of isard, its functions called in the page: `module('isard/geoplateforme').batiments3d()` */
  module(name: string): IsardObject;
  /** What a handle's call gave, as plain data */
  valueOf(object: IsardObject): Promise<unknown>;
  /** A property of an object of the page, as a handle; `set`: sets one */
  get(object: IsardObject, property: string): IsardObject;
  set(object: IsardObject, property: string, value: unknown): void;
}

const isRecordOf = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const isCamera = (value: unknown): value is MapCamera =>
  typeof value === 'object' &&
  value !== null &&
  'center' in value &&
  Array.isArray(value.center) &&
  'zoom' in value &&
  typeof value.zoom === 'number';

const isSurface = (value: unknown): value is { lonLat: [number, number]; height: number } =>
  typeof value === 'object' &&
  value !== null &&
  'lonLat' in value &&
  Array.isArray(value.lonLat) &&
  'height' in value &&
  typeof value.height === 'number';

/** The messages between a component and its page */
export class MapBridge {
  private send: ((text: string) => void) | undefined;
  private loaded = false;
  private readonly queue: string[] = [];
  private readonly pending = new Map<number, { resolve: (value: unknown) => void; reject: (error: Error) => void }>();
  private nextId = 1;
  private sentLayers = '[]';
  /** The ref's methods, made once: the ref and `onReady` give the same object */
  private view: IsardMapViewHandle | undefined;
  /** The app's functions the page calls back, by number */
  private readonly callbacks = new Map<number, (...args: unknown[]) => unknown>();
  /** isard's API through `invoke` messages */
  private readonly api = new IsardApi(
    ({ answer, ...call }) => {
      const id = this.nextId++;

      return new Promise((resolve, reject) => {
        this.pending.set(id, { resolve, reject });
        this.post({ kind: 'invoke', id, ...call, ...(answer ? { answer } : {}) });
      });
    },
    (fn) => {
      const id = this.nextId++;

      this.callbacks.set(id, fn);

      return id;
    },
  );

  /** `props`: the component's latest */
  constructor(private readonly props: () => MapViewProps) {}

  /** How to reach the page (the WebView's, the iframe's `postMessage`) */
  connect(send: (text: string) => void): void {
    this.send = send;
  }

  /** A message to the page, kept until it has loaded */
  post(message: ToPage): void {
    const text = JSON.stringify(message);

    if (this.loaded && this.send) this.send(text);
    else this.queue.push(text);
  }

  /** The app's layers, sent if they changed */
  setLayers(layers: MapLayer[]): void {
    const json = JSON.stringify(layers);

    if (json === this.sentLayers) return;
    this.sentLayers = json;
    this.post({ kind: 'layers', layers });
  }

  /** A call on the map, answered by the page */
  call<K extends CallName>(method: K, ...args: MapCalls[K]): Promise<unknown> {
    const id = this.nextId++;

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.post({ kind: 'call', id, method, args });
    });
  }

  /** A message of the page (the WebView's `onMessage`, the window's `message`); others' messages left out */
  receive(text: unknown): void {
    const message = readToApp(text);
    const props = this.props();

    switch (message?.kind) {
      case 'loaded': {
        // Loaded (again, after the WebView's process was restarted): the map made from the app's latest
        const layers = props.layers ?? [];

        this.loaded = true;
        this.sentLayers = JSON.stringify(layers);
        // The options' dates and references as the page reads them
        const options = this.api.plain(props.options ?? {});

        this.send?.(
          JSON.stringify({ kind: 'init', options: isRecordOf(options) ? options : {}, layers } satisfies ToPage),
        );
        this.queue.splice(0).forEach((queued) => {
          this.send?.(queued);
        });
        break;
      }
      case 'ready':
        props.onReady?.(this.handle());
        break;
      case 'result':
        this.settle(message.id, (p) => p.resolve(message.value));
        break;
      case 'failed':
        this.settle(message.id, (p) => p.reject(new Error(message.message)));
        break;
      case 'click':
        props.onClick?.(message.click);
        break;
      case 'moveend':
        props.onMoveEnd?.(message.camera);
        break;
      case 'event':
        this.callbacks.get(message.callback)?.(...message.args);
        break;
      case 'error':
        props.onError?.(message.message);
        break;
      case undefined:
        break;
    }
  }

  /** The view is gone: the calls still waiting fail */
  close(): void {
    this.pending.forEach(({ reject }) => {
      reject(new Error('isard: the map view is gone'));
    });
    this.pending.clear();
  }

  /** The ref's methods, the same object each time */
  handle(): IsardMapViewHandle {
    this.view ??= this.makeHandle();

    return this.view;
  }

  private makeHandle(): IsardMapViewHandle {
    const done = async (answer: Promise<unknown>) => {
      await answer;
    };

    return {
      setCamera: (camera) => done(this.call('setCamera', camera)),
      easeTo: (camera, duration) => done(this.call('easeTo', camera, duration)),
      flyTo: (camera, duration) => done(this.call('flyTo', camera, duration)),
      getCamera: async () => {
        const camera = await this.call('getCamera');

        if (!isCamera(camera)) throw new Error('isard: the page answered no camera');

        return camera;
      },
      pickSurface: async (point) => {
        const hit = await this.call('pickSurface', point);

        return isSurface(hit) ? hit : undefined;
      },
      api: this.api.object('map'),
      make: (name, ...args) => this.api.invoke({ target: 'module:isard', method: name, args, construct: true }),
      module: (name) => this.api.object(`module:${name}`),
      valueOf: (object) => this.api.valueOf(object),
      get: (object, property) => this.api.get(object, property),
      set: (object, property, value) => this.api.set(object, property, value),
    };
  }

  private settle(id: number, how: (p: { resolve: (value: unknown) => void; reject: (error: Error) => void }) => void) {
    const p = this.pending.get(id);

    if (!p) return;
    this.pending.delete(id);
    how(p);
  }
}

/** The bridge of a component: its page reached by `send`, its layers kept in step, its ref's methods */
export const useMapBridge = (
  props: MapViewProps,
  ref: ForwardedRef<IsardMapViewHandle>,
  send: (text: string) => void,
): MapBridge => {
  const latest = useRef(props);

  latest.current = props;

  const [bridge] = useState(() => new MapBridge(() => latest.current));

  bridge.connect(send);

  // Sends the app's layers to the page each time they change (compared as JSON: a new array of the same layers sends
  // nothing); before the page has loaded they wait in the bridge. Nothing to undo
  useEffect(() => {
    bridge.setLayers(props.layers ?? []);
  }, [bridge, props.layers]);

  // When the view goes away: the calls still waiting fail
  useEffect(() => () => bridge.close(), [bridge]);

  useImperativeHandle(ref, () => bridge.handle(), [bridge]);

  return bridge;
};
