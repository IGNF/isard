/**
 * The React components of the layers and settings, mounted on a map that writes down what it is asked: each
 * component's calls when it mounts, when a prop changes (a setter, or the layer made anew) and when it unmounts,
 * compared with `tests/fixtures/react-components.json` (`ISARD_RECORD_REACT_COMPONENTS=1` to write it again)
 */
import { expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { createElement, type FunctionComponent, type ReactNode } from 'react';
import { LayerOrder } from '../../src/bind/layers.ts';
import type { FeatureCollection } from '../../src/data/features.ts';
import type { ClipVolumeProps } from '../../src/generated/react/components.tsx';
import type { GeoMap } from '../../src/map.ts';
import { type Binding, MapContext } from '../../src/react/context.ts';
import * as components from '../../src/react/index.ts';
import { mounted } from './react-page.ts';

const FIXTURE = new URL('../../../../tests/fixtures/react-components.json', import.meta.url);

/** What the map and its layers were asked, in order */
let calls: unknown[][] = [];
let made = 0;

/** A value as the record writes it: a handle by its name, a function as such, an array of numbers as a list, data as it is */
const written = (value: unknown): unknown => {
  if (typeof value === 'function') return Reflect.get(value, 'handle') ?? 'function';
  if (Array.isArray(value)) return value.map(written);
  if (value instanceof Float32Array) return [...value];
  if (value && typeof value === 'object')
    return Reflect.get(value, 'handle') ?? Object.fromEntries(Object.entries(value).map(([k, v]) => [k, written(v)]));

  return value;
};

/** A layer, effect or other handle: every method written down */
const handle = (kind: string): object => {
  made += 1;
  const name = `${kind}#${made}`;

  return new Proxy(
    {},
    {
      get: (_, key) => {
        if (key === 'handle') return name;
        if (typeof key === 'symbol' || key === 'then') return undefined;

        return (...args: unknown[]) => {
          calls.push([name, key, ...args.map(written)]);
        };
      },
    },
  );
};

const RETURNS: Record<string, (...args: never[]) => unknown> = {
  add: () => handle('layer'),
  rebuildLayer: (_old: object, add: () => unknown) => add(),
  addCustomLayer: () => handle('custom'),
  addEffect: () => handle('effect'),
  hasLayer: () => true,
};

const fakeMap = (): GeoMap =>
  new Proxy(
    {},
    {
      get: (_, key) => {
        if (key === 'handle') return 'map';
        if (typeof key === 'symbol' || key === 'then') return undefined;

        return (...args: unknown[]) => {
          calls.push(['map', key, ...args.map(written)]);
          if (key === 'on') return () => calls.push(['map', 'off', args[0]]);

          return RETURNS[key]?.(...(args as never[]));
        };
      },
    },
  ) as GeoMap;

/** A component's calls through its life: mounted with each props in turn, then unmounted. The props are the
 * component's own: one it does not take does not compile */
const life = async <P extends object>(component: (props: P) => ReactNode, ...steps: P[]): Promise<unknown[][][]> => {
  const map = fakeMap();
  const binding: Binding = { map, order: new LayerOrder(map) };
  const page = mounted();
  const log: unknown[][][] = [];
  const render = (props: P): ReactNode =>
    createElement(MapContext.Provider, { value: binding }, createElement(component as FunctionComponent<P>, props));

  made = 0;
  for (const props of steps) {
    calls = [];
    await page.render(render(props));
    log.push(calls);
  }
  calls = [];
  await page.unmount();
  log.push(calls);

  return log;
};

const data: FeatureCollection = { type: 'FeatureCollection', features: [] };
const styleUrl = 'https://styles.test/city.json';
const box: ClipVolumeProps = { shape: 'box', position: [2, 48], width: 10, length: 10, height: 10 };
const wgsl = 'fn effect() {}';
const custom = { id: 'mine', render: () => undefined };

/** Each component with its props in turn: the second a change of style or setting, the third one that makes anew */
const CASES: Record<string, () => Promise<unknown[][][]>> = {
  Layer: () =>
    life<components.LayerProps>(
      components.Layer,
      { type: 'circles', data, color: '#f00' },
      { type: 'circles', data, color: '#00f', order: 2 },
      { type: 'lines', data, color: '#00f' },
    ),
  Circles: () => life(components.Circles, { data, radius: 3 }, { data, radius: 4, values: Float32Array.of(1) }),
  StreetWind: () =>
    life(
      components.StreetWind,
      { styleUrl, wind: [3, 1] },
      { styleUrl, wind: [4, 1], opacity: 0.5 },
      { styleUrl: 'https://styles.test/other.json', wind: [4, 1] },
    ),
  ClipVolume: () =>
    life(components.ClipVolume, box, { ...box, position: [2, 48] }, { ...box, width: 20, onChange: () => undefined }),
  FirstPerson: () =>
    life(
      components.FirstPerson,
      { lonLat: [2, 48], bearing: 0 },
      { lonLat: [2, 48], bearing: 0 },
      { lonLat: [2, 48.1], bearing: 30 },
    ),
  Viewshed: () =>
    life(components.Viewshed, { position: [2, 48], height: 10 }, { position: [2, 48], height: 12, range: 500 }),
  Effect: () =>
    life(components.Effect, { wgsl, values: [1] }, { wgsl, values: [2], enabled: false }, { wgsl, depth: true }),
  CustomLayer: () =>
    life(components.CustomLayer, { layer: custom }, { layer: custom, order: 3 }, { layer: { ...custom } }),
};

const recorded = async (): Promise<Record<string, unknown>> =>
  Object.fromEntries(
    await Object.entries(CASES).reduce<Promise<[string, unknown][]>>(
      async (done, [name, run]) => [...(await done), [name, await run()]],
      Promise.resolve([]),
    ),
  );

test('panoramas that do not load leave no empty layer on the map', async () => {
  let removed = 0;
  const failing = { ready: Promise.reject(new Error('404')), enter: () => undefined, remove: () => (removed += 1) };
  const said = console.error;

  console.error = () => undefined;
  RETURNS.addPanoramas = () => failing;
  try {
    await life(components.Panoramas, { url: 'https://photos.test/{image}.jpg', calibrationUrl: 'missing.csv' });
  } finally {
    Reflect.deleteProperty(RETURNS, 'addPanoramas');
    console.error = said;
  }
  expect(removed).toBe(1);
});

test('each component: its calls when it mounts, when its props change and when it unmounts, as recorded', async () => {
  // As JSON writes it: an undefined given is null
  const current: unknown = JSON.parse(JSON.stringify(await recorded()));

  if (process.env.ISARD_RECORD_REACT_COMPONENTS) writeFileSync(FIXTURE, `${JSON.stringify(current, null, 2)}\n`);
  expect(current).toEqual(JSON.parse(readFileSync(FIXTURE, 'utf8')));
});
