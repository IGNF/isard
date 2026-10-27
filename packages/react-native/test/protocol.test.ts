import { describe, expect, test } from 'bun:test';
import { layerSpec, planLayers, readToApp, readToPage } from '../src/protocol.ts';

const points = { type: 'FeatureCollection', features: [] };

describe('layers', () => {
  test('added, their data set again, built again on another option, removed', () => {
    const held = new Map([
      ['a', JSON.stringify({ type: 'circles', data: points, color: '#f00' })],
      ['b', JSON.stringify({ type: 'lines', data: points, width: 2 })],
      ['c', JSON.stringify({ type: 'fills', data: points })],
    ]);
    const moved = { type: 'FeatureCollection', features: [{ type: 'Feature', geometry: null, properties: {} }] };
    const plan = planLayers(held, [
      { id: 'a', type: 'circles', data: moved, color: '#f00' },
      { id: 'b', type: 'lines', data: points, width: 4 },
      { id: 'd', type: 'circles', data: points },
    ]);

    expect(plan.add.map((l) => l.id)).toEqual(['d']);
    expect(plan.data.map((l) => l.id)).toEqual(['a']);
    expect(plan.rebuild.map((l) => l.id)).toEqual(['b']);
    expect(plan.remove).toEqual(['c']);
  });

  test('the same layers: nothing to do', () => {
    const layer = { id: 'a', type: 'circles', data: points };
    const plan = planLayers(new Map([['a', JSON.stringify(layerSpec(layer))]]), [layer]);

    expect(plan).toEqual({ add: [], data: [], rebuild: [], remove: [] });
  });
});

describe('messages', () => {
  test('read from their text, each kind with its fields', () => {
    expect(readToApp('{"kind":"ready"}')).toEqual({ kind: 'ready' });
    expect(readToApp({ kind: 'result', id: 3, value: 1 })).toEqual({ kind: 'result', id: 3, value: 1 });
    expect(readToApp('{"kind":"result"}')).toBeUndefined();
    expect(readToApp('not json')).toBeUndefined();
    expect(readToApp('{"type":"webpackOk"}')).toBeUndefined();
    expect(readToPage({ kind: 'call', id: 1, method: 'getCamera', args: [] })?.kind).toBe('call');
    expect(readToPage({ kind: 'call', id: 1, method: 'remove', args: [] })).toBeUndefined();
    expect(readToPage({ kind: 'layers', layers: [{ id: 'a' }] })).toBeUndefined();
  });
});
