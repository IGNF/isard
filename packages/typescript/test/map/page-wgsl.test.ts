/**
 * What the map draws of the page's own WGSL (the effects, the ground layers, the shader layers) and the swipe between
 * layers, characterized: the engine's calls at creation, by each setter, on the engine made after a device loss, and at
 * removal. Recorded from the hand-written classes before they were declared in Rust; an intended difference is written
 * in the fixture's `stated`.
 *
 *   ISARD_RECORD_PAGE_WGSL=1 bun test test/map/page-wgsl.test.ts    records the fixture again
 */
import { expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { GeoMap } from '../../src/map.ts';
import { callsOf } from '../shared/engine-calls.ts';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, loseDevice, restoreDevice } = await mapHarness();

const PATH = join(import.meta.dir, '../../../../tests/fixtures/page-wgsl-calls.json');

const texture = { format: 'r8', width: 2, height: 1, data: Uint8Array.of(1, 2) };

interface Changed {
  remove(): void;
}

interface Case<T extends Changed> {
  add: (map: GeoMap) => T;
  steps: Record<string, (made: T, map: GeoMap) => void>;
}

const scene = <T extends Changed>(made: Case<T>) => made;

const CASES = {
  ground: scene({
    add: (map) =>
      map.addGround({
        code: 'ground',
        anchor: [2, 48],
        bounds: [1, 47, 3, 49],
        textures: { depth: texture },
        uniforms: { level: 0.5, color: [1, 0, 0, 1], kind: { type: 'u32', value: 3 } },
      }),
    steps: {
      setTexture: (layer) => layer.setTexture('depth', { ...texture, depth: 1 }),
      'setTexture empty': (layer) => layer.setTexture('other', { format: 'r32f', width: 4, height: 4 }),
      updateTexture: (layer) => layer.updateTexture('depth', Uint8Array.of(7), { x: 1, width: 1, height: 1 }),
      setUniform: (layer) => layer.setUniform('level', 2),
      'setUniform typed': (layer) => layer.setUniform('kind', 4),
      setBounds: (layer) => layer.setBounds([0, 40, 5, 50]),
      setVisible: (layer) => layer.setVisible(false),
    },
  }),
  groundDefaults: scene({ add: (map) => map.addGround({ code: 'ground', anchor: [0, 0] }), steps: {} }),
  shader: scene({
    add: (map) =>
      map.addShaderLayer({
        code: 'shader',
        anchor: [2, 48],
        altitude: 30,
        attributes: { p: { data: [0, 1, 2], size: 3 }, c: { data: Float32Array.of(5), size: 1, instanced: true } },
        indices: [0, 1, 2],
        vertices: 3,
        topology: 'lines',
        blend: 'opaque',
        cull: true,
        uniforms: { t: 1 },
        textures: { icon: texture },
      }),
    steps: {
      setAttribute: (layer) => layer.setAttribute('p', { data: [3, 4, 5], size: 3 }),
      setIndices: (layer) => layer.setIndices([2, 1, 0]),
      setCounts: (layer) => layer.setCounts({ instances: 4 }),
      setAnchor: (layer) => layer.setAnchor([3, 49], 10),
      'setAnchor on the ground': (layer) => layer.setAnchor([4, 50]),
      setUniform: (layer) => layer.setUniform('t', [2]),
      setTexture: (layer) => layer.setTexture('icon', { ...texture, height: 1 }),
      updateTexture: (layer) => layer.updateTexture('icon', Uint8Array.of(9), { layer: 1, width: 1, height: 1 }),
      setVisible: (layer) => layer.setVisible(false),
    },
  }),
  shaderDefaults: scene({ add: (map) => map.addShaderLayer({ code: 'shader', anchor: [0, 0] }), steps: {} }),
  effect: scene({
    add: (map) => map.addEffect({ wgsl: 'effect', values: [1, 2], depth: true, ids: true, order: 3 }),
    steps: {
      setValues: (effect) => effect.setValues(Array.from({ length: 50 }, (_, i) => i)),
      setEnabled: (effect) => effect.setEnabled(false),
    },
  }),
  effectDefaults: scene({ add: (map) => map.addEffect({ wgsl: 'effect' }), steps: {} }),
  swipe: scene({
    add: (map) => map.addGround({ code: 'ground', anchor: [0, 0] }),
    steps: {
      setSwipe: (layer, map) => map.setSwipe({ position: 100, layers: [layer] }),
      'setSwipe on the right': (layer, map) =>
        map.setSwipe({ position: 50, layers: [], other: [layer], side: 'right' }),
      'setSwipe undefined': (_, map) => map.setSwipe(undefined),
      'setSwipe again': (layer, map) => map.setSwipe({ position: 80, layers: [layer] }),
    },
  }),
};

type Recorded = Record<
  string,
  { added: string[]; steps: Record<string, string[]>; restored: string[]; removed: string[] }
>;

/** A case's calls: added, changed step by step, given again to the engine made after a device loss, removed there */
const record = async <T extends Changed>({ add, steps }: Case<T>): Promise<Recorded[string]> => {
  const { map, engine } = await create({});
  const during = (on: FakeEngine, run: () => void): string[] => {
    const from = on.calls.length;

    run();

    return callsOf(on, from);
  };
  const kept: { made?: T } = {};
  const added = during(engine, () => {
    kept.made = add(map);
  });
  const { made } = kept;

  if (!made) throw new Error('nothing added');

  const changed = Object.fromEntries(
    Object.entries(steps).map(([name, run]) => [name, during(engine, () => run(made, map))]),
  );

  await loseDevice(map);
  await restoreDevice();

  const next = map.engine as unknown as FakeEngine;
  const restored = callsOf(next).filter((call) => /Effect|Ground|Shader|Swipe/.test(call));

  return { added, steps: changed, restored, removed: during(next, () => made.remove()) };
};

test("the page's WGSL and the swipe: the engine's calls, as recorded", async () => {
  const recorded: Recorded = {
    ground: await record(CASES.ground),
    groundDefaults: await record(CASES.groundDefaults),
    shader: await record(CASES.shader),
    shaderDefaults: await record(CASES.shaderDefaults),
    effect: await record(CASES.effect),
    effectDefaults: await record(CASES.effectDefaults),
    swipe: await record(CASES.swipe),
  };

  if (process.env.ISARD_RECORD_PAGE_WGSL) {
    const previous = JSON.parse(readFileSync(PATH, 'utf8')) as { stated: unknown[] };

    writeFileSync(PATH, `${JSON.stringify({ ...previous, recorded }, null, 2)}\n`);
  }
  expect(recorded).toEqual((JSON.parse(readFileSync(PATH, 'utf8')) as { recorded: Recorded }).recorded);
});
