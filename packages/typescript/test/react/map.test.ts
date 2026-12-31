/** `<IsardMap>`: the map made when it mounts and destroyed when it unmounts, its events, options and camera as props */
import { expect, mock, spyOn, test } from 'bun:test';
import { createElement, type ReactNode } from 'react';
import type { GeoMap } from '../../src/map.ts';
import type { MapEvents } from '../../src/types.ts';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';
import { mounted } from './react-page.ts';

const { frames, gpu, maps } = await mapHarness();
const { IsardMap, Layer, useMap } = await import('../../src/react/index.ts');

type Props = Parameters<typeof IsardMap>[0];

/** The options of a map that asks the network for nothing */
const QUIET = { basemap: 'none', attributionControl: false, workers: false } as const satisfies Props;
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

/** `<IsardMap>` mounted with `props` (and what is in it), its map made: the map, its engine, and `give` for other
 * props */
const mountedMap = async (props: Props = {}, child?: ReactNode) => {
  const page = mounted();
  const made: GeoMap[] = [];
  const give = (next: Props) =>
    page.render(
      createElement(
        IsardMap,
        {
          ...QUIET,
          ...next,
          onLoad: (map) => {
            made.push(map);
            maps.push(map);
          },
        },
        child,
      ),
    );

  await give(props);
  // The engine is made asynchronously; what the map's arrival renders is waited for by the next render
  await settled();
  await give(props);

  const [map] = made;

  if (!map) throw new Error('no map');

  return { page, map, engine: map.engine as unknown as FakeEngine, made, give };
};

/** A child of the map: the map it is given at each render goes into `seen` */
const Child = ({ seen }: { seen: Set<GeoMap | undefined> }) => {
  seen.add(useMap());

  return null;
};

test('made once with its options, its children given the map, destroyed when unmounted', async () => {
  const seen = new Set<GeoMap | undefined>();
  const { page, map, engine, made, give } = await mountedMap(
    { center: [2, 48], zoom: 12 },
    createElement(Child, { seen }),
  );

  expect(map.getCamera()).toEqual({ center: [2, 48], zoom: 12, pitch: 0, bearing: 0 });
  await give({ center: [2, 48], zoom: 12 });
  expect(made).toHaveLength(1);
  // Drawn once there is a map, never before
  expect([...seen]).toEqual([map]);
  expect(engine.freed).toBe(false);
  await page.unmount();
  expect(engine.freed).toBe(true);
});

test('unmounted before its engine is made: the map is destroyed, `onLoad` not called', async () => {
  const { GpuFakeEngine } = await import('../shared/fakes.ts');
  const page = mounted();
  const onLoad = mock(() => undefined);
  const before = GpuFakeEngine.instances.length;
  let release = (): void => undefined;

  GpuFakeEngine.gate = new Promise((resolve) => {
    release = resolve;
  });
  await page.render(createElement(IsardMap, { ...QUIET, onLoad }));
  await page.unmount();
  release();
  await settled();
  expect(onLoad).not.toHaveBeenCalled();
  expect(GpuFakeEngine.instances.slice(before).map((engine) => engine.freed)).toEqual([true]);
});

test('a map that cannot be made is told to `onError`', async () => {
  const page = mounted();
  const errors: unknown[] = [];

  gpu.adapter = null;
  try {
    await page.render(createElement(IsardMap, { ...QUIET, onError: (error) => errors.push(error) }));
    await settled();
  } finally {
    gpu.adapter = {};
  }
  expect(errors).toHaveLength(1);
  expect(errors[0]).toBeInstanceOf(Error);
  await page.unmount();
});

test('each event goes to its prop, the one of the last render; none once unmounted', async () => {
  const [first, second, time] = [mock(() => undefined), mock(() => undefined), mock(() => undefined)];
  const { page, map, give } = await mountedMap({ onClick: first });
  const click = { point: [1, 2] as [number, number], lonLat: [3, 4] as [number, number] };

  map.emit('click', click);
  expect(first.mock.calls as unknown[][]).toEqual([[click]]);
  await give({ onClick: second, onTime: time });
  map.emit('click', click);
  expect(first).toHaveBeenCalledTimes(1);
  expect(second).toHaveBeenCalledTimes(1);
  map.setTime(1000);
  expect(time).toHaveBeenCalledTimes(1);
  await page.unmount();
  map.emit('click', click);
  expect(second).toHaveBeenCalledTimes(1);
});

test("the camera's moves: onMoveStart, onMove and onMoveEnd with the camera", async () => {
  const told: [string, number][] = [];
  const { page, map } = await mountedMap({
    zoom: 3,
    onMoveStart: ({ zoom }) => told.push(['start', zoom]),
    onMove: ({ zoom }) => told.push(['move', zoom]),
    onMoveEnd: ({ zoom }) => told.push(['end', zoom]),
  });

  frames.flush();
  told.length = 0;
  map.setCamera({ zoom: 5 });
  // The engine asks for this frame itself, its stand-in does not
  map.requestRender();
  frames.flush();
  expect(told).toEqual([
    ['start', 5],
    ['move', 5],
    ['end', 5],
  ]);
  await page.unmount();
});

test('an option changed is set on the map, the others left; one read at creation only makes no other map', async () => {
  const { page, map, made, give } = await mountedMap({ background: '#000000', maxZoom: 18 });
  const setBackground = spyOn(map, 'setBackground');
  const setMaxZoom = spyOn(map, 'setMaxZoom');

  await give({ background: '#ffffff', maxZoom: 18 });
  expect(setBackground.mock.calls).toEqual([['#ffffff']]);
  expect(setMaxZoom).not.toHaveBeenCalled();
  await give({ background: '#ffffff', maxZoom: 18, body: 'moon' });
  expect(made).toHaveLength(1);
  expect(setBackground).toHaveBeenCalledTimes(1);
  await page.unmount();
});

test('`camera` is followed, unless the map is there already; `center` and `zoom` are left to the gestures', async () => {
  const { page, map, engine, give } = await mountedMap({ camera: { center: [2, 48], zoom: 10 } });
  const sets = () => engine.args('setCamera').length;

  await give({ camera: { center: [3, 48], zoom: 11 } });
  expect(map.getCamera()).toMatchObject({ center: [3, 48], zoom: 11 });

  // The position a gesture reached, given back from `onMove`: nothing set again
  const before = sets();

  map.setCamera({ zoom: 12 });
  await give({ camera: map.getCamera() });
  expect(sets()).toBe(before + 1);
  // As MapLibre's object, the map there already
  map.setCamera({ center: [5, 45] });
  await give({ camera: { center: { lng: 5, lat: 45 }, zoom: 12 } });
  expect(sets()).toBe(before + 2);
  await give({ camera: map.getCamera(), zoom: 4 });
  expect(map.getCamera().zoom).toBe(12);
  await page.unmount();
});

test('`hoverPicking` is given to the map, taken back with the prop', async () => {
  const hoverPicking = { radius: 4 };
  const { page, map, give } = await mountedMap({ hoverPicking });

  expect(map.hoverPicking).toBe(hoverPicking);
  await give({});
  expect(map.hoverPicking).toEqual({});
  await page.unmount();
});

test('gestures written inline are not set again over those the application set', async () => {
  const { page, map, give } = await mountedMap({ gestures: { doubleClickZoom: true } });

  map.setGestures({ doubleClickZoom: false });
  await give({ gestures: { doubleClickZoom: true } });
  expect(map.getGestures().doubleClickZoom).toBe(false);
  // Another value is set
  await give({ gestures: { dragPan: false } });
  expect(map.getGestures()).toMatchObject({ dragPan: false, doubleClickZoom: true });
  await page.unmount();
});

test("a layer's refused color is told as its failure: the map stays, the layer as it was, a good color taken", async () => {
  const told: MapEvents['error'][] = [];
  const onMapError = (event: MapEvents['error']) => told.push(event);
  const layer = (style: object) => createElement(Layer, { type: 'circles', data, onLayer, ...style } as never);
  const data: never[] = [];
  const layers: unknown[] = [];
  const onLayer = (made: unknown) => layers.push(made);
  const page = mounted();
  const give = (child: ReactNode) =>
    page.render(createElement(IsardMap, { ...QUIET, onMapError, onLoad: (map) => maps.push(map) }, child));
  const color = () => {
    const engine = maps.at(-1)?.engine as unknown as FakeEngine;

    return JSON.parse(String(engine.last('styleFeatures')?.[2])).color;
  };

  await give(layer({ color: 'nocolor' }));
  await settled();
  // Refused at its creation: told once
  await give(layer({ color: 'nocolor' }));
  await give(layer({ color: 'nocolor' }));
  expect(told.map(({ message }) => message.includes('nocolor'))).toEqual([true]);

  await give(layer({ color: 'red' }));
  expect(color()).toBe('red');
  await give(layer({ color: 'nocolor', radius: 9 }));
  expect(told).toHaveLength(2);
  expect(told[1]?.layer).toBe(layers[0] as never);
  // What was refused with the color is given with the next one
  await give(layer({ color: 'blue', radius: 9 }));
  expect(layers).toHaveLength(1);

  const engine = maps.at(-1)?.engine as unknown as FakeEngine;

  expect(JSON.parse(String(engine.last('styleFeatures')?.[2]))).toMatchObject({ color: 'blue', radius: 9 });
  await page.unmount();
});

test('a refused prop is told once while others written inline change; what was taken with it is known', async () => {
  const told: string[] = [];
  const point = (lon: number) => [
    { type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: [lon, 45] } },
  ];
  const [first, second] = [point(1), point(2)];
  let handle: { features(): { geometry: unknown }[]; getStyle(): object } | undefined;
  const page = mounted();
  const give = async (style: object) => {
    const child = createElement(Layer, {
      type: 'circles',
      onLayer: (made: unknown) => {
        handle = made as typeof handle;
      },
      ...style,
    } as never);

    await page.render(
      createElement(
        IsardMap,
        { ...QUIET, onMapError: ({ message }) => told.push(message), onLoad: (map) => maps.push(map) },
        child,
      ),
    );
    await settled();
  };
  const throwing = () => () => {
    throw new Error('no radius');
  };

  // At its creation, whole
  await give({ data: first, color: 'nocolor', filter: () => true });
  await give({ data: first, color: 'nocolor', filter: () => true });
  await give({ data: first, color: 'nocolor', filter: () => true });
  expect(told).toHaveLength(1);

  await give({ data: first, color: 'red', radius: 4 });
  await give({ data: second, color: 'nocolor', radius: 4, filter: () => true });
  await give({ data: second, color: 'nocolor', radius: 4, filter: () => true });
  expect(told).toHaveLength(2);
  expect(handle?.features()).toEqual(second as never);
  expect(handle?.getStyle()).toMatchObject({ color: 'red' });
  // A function written inline that throws is another one at each render
  await give({ data: second, color: 'red', radius: throwing() });
  await give({ data: second, color: 'red', radius: throwing() });
  expect(told).toHaveLength(3);
  // Another refused value is told
  await give({ data: second, color: 'nocolor', radius: 4 });
  expect(told).toHaveLength(4);
  // Back to what was accepted first: the data too
  await give({ data: first, color: 'red', radius: 4 });
  expect(handle?.features()).toEqual(first as never);
  await page.unmount();
});

test('data refused beside the style, the filter or the values it replaces comes with those it is given with', async () => {
  const told: string[] = [];
  const point = (properties: object) => ({
    type: 'Feature',
    properties,
    geometry: { type: 'Point', coordinates: [1, 45] },
  });
  const by = (name: string) => (properties: Record<string, string>) => {
    if (!properties[name]) throw new Error(`no ${name}`);

    return properties[name];
  };
  const [first, second] = [[point({ hue: 'red' })], [point({ tint: 'blue' }), point({ tint: 'green' })]];
  const [byHue, byTint] = [by('hue'), by('tint')];
  const [hasHue, hasTint] = [by('hue'), by('tint')];
  const [one, two] = [Float32Array.of(1), Float32Array.of(2, 3)];
  const made: { features(): unknown[]; getStyle(): object }[] = [];
  const onLayer = (layer: unknown) => made.push(layer as (typeof made)[number]);
  const page = mounted();
  const show = async (description: object) => {
    await page.render(
      createElement(
        IsardMap,
        { ...QUIET, onMapError: ({ message }) => told.push(message), onLoad: (map) => maps.push(map) },
        createElement(Layer, { type: 'circles', onLayer, ...description } as never),
      ),
    );
    await settled();
  };
  const sequences: { given: object[]; refusals: number }[] = [
    // Each refused beside the other's former value
    { given: [{ data: second, color: byTint }], refusals: 0 },
    // Refused with the former style, then valid with the next
    {
      given: [
        { data: second, color: byHue },
        { data: second, color: 'red' },
      ],
      refusals: 1,
    },
    {
      given: [
        { data: second, color: byHue },
        { data: second, color: byTint },
      ],
      refusals: 1,
    },
    { given: [{ data: second, color: 'red', values: two }], refusals: 0 },
  ];

  for (const { given, refusals } of sequences) {
    await show({ data: first, color: byHue, values: one });
    told.length = 0;
    for (const description of given) await show({ values: one, ...description });
    // The same again: nothing refused, nothing made
    const layers = made.length;

    await show({ values: one, ...given.at(-1) });
    expect(made).toHaveLength(layers);
    expect(made.at(-1)?.features()).toEqual(second as never);
    expect(told).toHaveLength(refusals);
  }

  const engine = maps.at(-1)?.engine as unknown as FakeEngine;

  expect(engine.last('setFeatureValues')?.[1]).toEqual(two);
  await show({ data: first, color: 'red', filter: hasHue });
  told.length = 0;
  await show({ data: second, color: 'red', filter: hasTint });
  expect(made.at(-1)?.features()).toEqual(second as never);
  expect(told).toEqual([]);
  await page.unmount();
});

test('values a network refuses, at its mount or later: told once, the network there before kept, none left behind', async () => {
  const told: string[] = [];
  const made: unknown[] = [];
  const network = { type: 'network', nodes: new Float64Array([5, 45, 6, 45]), edges: Uint32Array.of(0, 1) };
  const page = mounted();
  const show = async (values: Float32Array) => {
    await page.render(
      createElement(
        IsardMap,
        {
          ...QUIET,
          onMapError: ({ message }) => told.push(message),
          onLoad: (map) => {
            maps.push(map);
            Object.assign(map.engine, {
              setNetworkValues: (_: number, given: Float32Array) => {
                if (given.length !== 2) throw new Error('one value per node');
              },
            });
          },
        },
        createElement(Layer, { ...network, values, onLayer: (layer: unknown) => made.push(layer) } as never),
      ),
    );
    await settled();
  };
  const onMap = () => (maps.at(-1) as unknown as { layers: unknown[] }).layers;

  await show(Float32Array.of(1));
  await show(Float32Array.of(1));
  expect([onMap().length, made.length, told.length]).toEqual([0, 0, 1]);
  await show(Float32Array.of(1, 2));
  expect([onMap().length, made.length, told.length]).toEqual([1, 1, 1]);
  await show(Float32Array.of(3));
  await show(Float32Array.of(4));
  expect([onMap().length, made.length, told.length]).toEqual([1, 1, 2]);
  expect(onMap()).toEqual([made[0]]);
  await page.unmount();
});

test('a camera refused, written inline, is told once though telling it renders again', async () => {
  const told: string[] = [];
  const onMapError = ({ message }: MapEvents['error']) => told.push(message);
  const { page, give } = await mountedMap({ onMapError });

  for (const _ of [1, 2, 3]) await give({ onMapError, camera: { center: [Number.NaN, 0] } });
  expect(told).toHaveLength(1);
  await give({ onMapError, camera: { center: [2, 45] } });
  await give({ onMapError, camera: { center: [Number.NaN, 0] } });
  expect(told).toHaveLength(2);
  await give({ onMapError });
  await give({ onMapError, camera: { center: [Number.NaN, 0] } });
  expect(told).toHaveLength(3);
  await page.unmount();
});

test('an option of the map refused is told, the map kept', async () => {
  const told: string[] = [];
  const onMapError = ({ message }: MapEvents['error']) => told.push(message);
  const { page, give } = await mountedMap({ onMapError });

  await give({ onMapError, background: 'nocolor' });
  expect(told).toHaveLength(1);
  expect(told[0]).toContain('nocolor');
  await page.unmount();
});
