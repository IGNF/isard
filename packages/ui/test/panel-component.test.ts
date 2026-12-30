/** What the `<Panel>` component does when a prop is given, changes or is taken away */
import { expect, test } from 'bun:test';
import type { GeoMap, LonLat } from 'isard';
import { createElement } from 'react';
import { LayerOrder } from '../../typescript/src/bind/layers.ts';
import { MapContext } from '../../typescript/src/react/context.ts';
import { mounted } from '../../typescript/test/react/react-page.ts';
import type { Panel as PanelHandle } from '../src/overlay.ts';
import { Panel, type PanelProps } from '../src/react/Panel.tsx';

test("a panel's prop taken away goes back to its default", async () => {
  const page = mounted();
  const shown: unknown[] = [];
  const read = (panel: PanelHandle) =>
    ['width', 'heading', 'pitch', 'height'].map((name) => Reflect.get(panel, name) as number);
  const map = {
    getContainer: () => page.element,
    positionOverlay: (panel: PanelHandle) => shown.push(read(panel)),
    // Put on the map after its first placement
    attachOverlay: (panel: PanelHandle) => shown.push(read(panel)),
    detachOverlay: () => undefined,
  };
  const at = { lonLat: [2, 48] as LonLat, width: 4 };
  const { ownerDocument } = page.element;
  const binding = { map: map as unknown as GeoMap, order: new LayerOrder({ arrangeLayer: () => undefined }) };
  const render = (props: PanelProps) =>
    page.render(createElement(MapContext.Provider, { value: binding }, createElement(Panel, props)));

  Reflect.set(globalThis, 'document', ownerDocument);
  try {
    await render({ ...at, heading: 90, pitch: 10, height: 3 });
    expect(shown.at(-1)).toEqual([4, 90, 10, 3]);
    await render(at);
    expect(shown.at(-1)).toEqual([4, 0, 0, 0]);
    await page.unmount();
  } finally {
    Reflect.deleteProperty(globalThis, 'document');
  }
});
