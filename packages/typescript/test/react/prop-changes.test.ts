/** What the hand-written React components do when a prop is given, changes or is taken away */
import { expect, test } from 'bun:test';
import { createElement, type FunctionComponent, useContext } from 'react';
import { LayerOrder } from '../../src/bind/layers.ts';
import type { CustomLayerInterface } from '../../src/layers/custom.ts';
import type { Layer } from '../../src/layers/layers.ts';
import type { GeoMap } from '../../src/map.ts';
import { CustomLayer } from '../../src/react/CustomLayer.tsx';
import { MapContext } from '../../src/react/context.ts';
import { type MapEventProps, useMapEvents } from '../../src/react/IsardMap.tsx';
import { Panel, type PanelProps } from '../../src/react/Panel.tsx';
import type { LonLat } from '../../src/types.ts';
import type { Panel as PanelHandle } from '../../src/ui/overlay.ts';
import { mounted } from './react-page.ts';

/** A component on a map, given its props by `render` */
const onMap = <P extends object>(
  map: object,
  component: FunctionComponent<P>,
  order = new LayerOrder({ arrangeLayers: () => undefined }),
) => {
  const page = mounted();
  const binding = { map: map as GeoMap, order };
  const render = (props: P) =>
    page.render(createElement(MapContext.Provider, { value: binding }, createElement(component, props)));

  return { render, unmount: page.unmount };
};

const Events: FunctionComponent<MapEventProps> = (props) => {
  useMapEvents(useContext(MapContext)?.map, props);

  return null;
};

test('a map is listened to only for the events whose prop is given', async () => {
  const listeners = new Map<string, (event: unknown) => void>();
  const on = (type: string, listener: (event: unknown) => void) => {
    listeners.set(type, listener);

    return () => listeners.delete(type);
  };
  const { render, unmount } = onMap({ on }, Events);
  const clicks: string[] = [];

  await render({ onClick: () => clicks.push('first') });
  expect([...listeners.keys()]).toEqual(['click']);

  const listener = listeners.get('click');

  // Another function: called from now on, the map still listened to by the same listener
  await render({ onClick: () => clicks.push('second') });
  expect(listeners.get('click')).toBe(listener as never);
  listener?.({});
  expect(clicks).toEqual(['second']);

  await render({ onClick: () => undefined, onHover: () => undefined });
  expect([...listeners.keys()].sort()).toEqual(['click', 'hover']);

  await render({ onClick: () => undefined });
  expect([...listeners.keys()]).toEqual(['click']);

  await unmount();
  expect(listeners.size).toBe(0);
});

test('a custom layer made anew keeps the order it was given last', async () => {
  const placed: number[] = [];
  const order = new LayerOrder({ arrangeLayers: () => undefined });
  const place = order.place.bind(order);

  order.place = (layer, at, options) => {
    // A layer placed for the first time: `old` is given for one that only moves
    if (!options?.old) placed.push(at);
    place(layer, at, options);
  };

  const map = {
    addCustomLayer: () => ({ moveBefore: () => undefined, remove: () => undefined }) as unknown as Layer,
    hasLayer: () => true,
  };
  const { render, unmount } = onMap(map, CustomLayer, order);
  const drawing: CustomLayerInterface = { id: 'mine', render: () => undefined };

  await render({ layer: drawing, order: 0 });
  await render({ layer: drawing, order: 5 });
  await render({ layer: { ...drawing }, order: 5 });
  expect(placed).toEqual([0, 5]);
  await unmount();
});

test("a panel's prop taken away goes back to its default", async () => {
  const shown: unknown[] = [];
  const read = (panel: PanelHandle) =>
    ['width', 'heading', 'pitch', 'height'].map((name) => Reflect.get(panel, name) as number);
  const map = {
    positionOverlay: (panel: PanelHandle) => shown.push(read(panel)),
    // Put on the map after its first placement
    attachOverlay: (panel: PanelHandle) => shown.push(read(panel)),
    detachOverlay: () => undefined,
  };
  const { render, unmount } = onMap<PanelProps>(map, Panel);
  const at = { lonLat: [2, 48] as LonLat, width: 4 };
  const { ownerDocument } = mounted().element;

  Reflect.set(globalThis, 'document', ownerDocument);
  try {
    await render({ ...at, heading: 90, pitch: 10, height: 3 });
    expect(shown.at(-1)).toEqual([4, 90, 10, 3]);
    await render(at);
    expect(shown.at(-1)).toEqual([4, 0, 0, 0]);
    await unmount();
  } finally {
    Reflect.deleteProperty(globalThis, 'document');
  }
});
