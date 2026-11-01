import { describe, expect, test } from 'bun:test';
import { MapBridge, type MapViewProps } from '../src/bridge.ts';
import type { ToPage } from '../src/protocol.ts';

/** A bridge whose page records what it is sent */
const bridged = (props: MapViewProps = {}) => {
  const sent: ToPage[] = [];
  const bridge = new MapBridge(() => props);

  bridge.connect((text) => sent.push(JSON.parse(text)));

  return { bridge, sent, props };
};

describe('the bridge', () => {
  test('keeps its messages until the page has loaded, the map made from the latest props first', () => {
    const props: MapViewProps = { options: { zoom: 3 }, layers: [] };
    const { bridge, sent } = bridged(props);

    void bridge.call('getCamera');
    props.layers = [{ id: 'a', type: 'circles', data: { type: 'FeatureCollection', features: [] } }];
    expect(sent).toEqual([]);
    bridge.receive('{"kind":"loaded"}');
    expect(sent.map((m) => m.kind)).toEqual(['init', 'call']);
    expect(sent[0]).toEqual({ kind: 'init', options: { zoom: 3 }, layers: props.layers });
  });

  test('sends layers that changed only', () => {
    const { bridge, sent } = bridged();

    bridge.receive({ kind: 'loaded' });
    bridge.setLayers([]);
    bridge.setLayers([{ id: 'a', type: 'lines' }]);
    bridge.setLayers([{ id: 'a', type: 'lines' }]);
    expect(sent.map((m) => m.kind)).toEqual(['init', 'layers']);
  });

  test('answers calls as promises, a failure as an error, and fails those left when it closes', async () => {
    const { bridge } = bridged();
    const handle = bridge.handle();

    bridge.receive({ kind: 'loaded' });

    const camera = handle.getCamera();

    bridge.receive({ kind: 'result', id: 1, value: { center: [2, 48], zoom: 12, pitch: 0, bearing: 0 } });
    expect(await camera).toEqual({ center: [2, 48], zoom: 12, pitch: 0, bearing: 0 });

    const flight = handle.flyTo({ zoom: 3 });

    bridge.receive({ kind: 'failed', id: 2, message: 'no' });
    expect(flight).rejects.toThrow('no');

    const left = handle.setCamera({ zoom: 1 });

    bridge.close();
    expect(left).rejects.toThrow('gone');
  });

  test("passes the page's events to the props, others' messages left out", () => {
    const seen: string[] = [];
    const { bridge } = bridged({
      onReady: () => seen.push('ready'),
      onClick: ({ lonLat }) => seen.push(`click ${lonLat}`),
      onMoveEnd: ({ zoom }) => seen.push(`moveend ${zoom}`),
      onError: (message) => seen.push(`error ${message}`),
    });

    bridge.receive({ kind: 'ready' });
    bridge.receive({ kind: 'click', click: { point: [1, 2], lonLat: [3, 4], feature: undefined } });
    bridge.receive({ kind: 'moveend', camera: { center: [0, 0], zoom: 5, pitch: 0, bearing: 0 } });
    bridge.receive({ kind: 'error', message: 'oops' });
    bridge.receive('{"source":"react-devtools"}');
    expect(seen).toEqual(['ready', 'click 3,4', 'moveend 5', 'error oops']);
  });

  test("gives onReady the ref's handle, the same object each time", () => {
    const views: unknown[] = [];
    const { bridge } = bridged({ onReady: (view) => views.push(view) });

    bridge.receive({ kind: 'ready' });
    bridge.receive({ kind: 'ready' });
    expect(views).toHaveLength(2);
    expect(views[0]).toBe(bridge.handle());
    expect(views[1]).toBe(views[0]);
  });
});
