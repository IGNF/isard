import { expect, spyOn, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { GeoMap } from '../../src/map.ts';
import { Interaction, keyAction, keyCamera } from '../../src/ui/interaction.ts';
import type { Camera } from '../../src/wasm/isard_webgpu.js';

/** The page's controls recorded (`tests/fixtures/camera-trajectories.json`, `controls`): what a key asks of the camera,
 * a fling's inertia, the wheel's eased zoom and the street-level flight, frame by frame at 60 Hz. `UPDATE=1` writes
 * them; the Rust test (`crates/domain/map/tests/controls.rs`) reads them */
const FIXTURE = join(import.meta.dir, '../../../../tests/fixtures/camera-trajectories.json');
const FRAME = 1000 / 60;

type Call = [string, ...number[]];

/** A map with what the controls call, each call recorded; `animate`'s step run by hand */
const fakeMap = (calls: Call[], eye?: { lonLat: [number, number]; height: number; bearing: number; pitch: number }) => {
  let step: ((now: number) => boolean) | undefined;
  let firstPerson = eye ? { ...eye, fov: 75 } : undefined;
  const target = { addEventListener: () => {}, removeEventListener: () => {} };
  const map = {
    canvas: target,
    getContainer: () => target,
    on: () => () => {},
    requestRender: () => {},
    animate: (s: (now: number) => boolean) => {
      step = s;
    },
    getFirstPerson: () => firstPerson,
    setFirstPerson: (view: NonNullable<typeof firstPerson>) => {
      firstPerson = view;
      calls.push(['eye', view.lonLat[0], view.lonLat[1], view.height]);
    },
    engine: {
      pan: (x0: number, y0: number, x1: number, y1: number) => calls.push(['pan', x0, y0, x1, y1]),
      zoomAt: (delta: number, x: number, y: number) => calls.push(['zoom', delta, x, y]),
    },
  };
  const run = (start: number, frames: number) => {
    for (let i = 0; i < frames && step; i++) if (!step(start + i * FRAME)) step = undefined;
  };

  return { map: map as unknown as GeoMap, run };
};

const camera: Camera = { center: [2.35, 48.85], zoom: 13, pitch: 50, bearing: 30 };
const keys: [string, boolean][] = [
  ['ArrowLeft', false],
  ['ArrowUp', false],
  ['ArrowRight', true],
  ['ArrowDown', true],
  ['+', false],
  ['-', true],
  ['0', false],
];

test('the controls recorded', () => {
  const now = spyOn(performance, 'now').mockReturnValue(1000);
  const recorded = {
    about:
      "The page's controls, recorded from ui/interaction.ts (each frame at 60 Hz): `keys` the camera a key asks for " +
      'from `camera` (an ease of 300 ms), `inertia` the pans of a fling released at 1000 ms after its trail, `wheel` the ' +
      "zooms of two notches, `flight` the street-level eye's [lon, lat, height] while W and E are held",
    camera,
    keys: keys.map(([key, shift]) => {
      const action = keyAction(key, shift);

      return { key, shift, asked: action ? keyCamera(action, camera) : undefined };
    }),
    inertia: (() => {
      const calls: Call[] = [];
      const { map, run } = fakeMap(calls);
      const controls = new Interaction(map) as unknown as {
        trail: [number, number, number][];
        inertia: (now: number, from: [number, number]) => void;
      };

      controls.trail = [
        [960, 6, 2],
        [976, 7, 2],
        [992, 8, 3],
      ];
      controls.inertia(1000, [400, 300]);
      run(1000 + FRAME, 600);

      return { trail: controls.trail, release: [1000, 400, 300], pans: calls.map((c) => c.slice(1)) };
    })(),
    wheel: (() => {
      const calls: Call[] = [];
      const { map, run } = fakeMap(calls);
      const controls = new Interaction(map) as unknown as { zoomBy: (delta: number, at: [number, number]) => void };

      // Two notches of a mouse (100 px each, 1/3 of a level), the second two frames after the first
      controls.zoomBy(-1 / 3, [200, 150]);
      run(1000, 2);
      controls.zoomBy(-1 / 3, [200, 150]);
      run(1000 + 2 * FRAME, 120);

      return { notches: [-1 / 3, -1 / 3], at: [200, 150], zooms: calls.map((c) => c[1]) };
    })(),
    flight: (() => {
      const calls: Call[] = [];
      const eye = { lonLat: [2.35, 48.85] as [number, number], height: 20, bearing: 30, pitch: 90 };
      const { map, run } = fakeMap(calls, eye);
      const controls = new Interaction(map) as unknown as { fly: (code: string) => void };

      controls.fly('KeyW');
      controls.fly('KeyE');
      run(1000, 30);

      return { eye, keys: ['KeyW', 'KeyE'], eyes: calls.map((c) => c.slice(1)) };
    })(),
  };
  const fixture = JSON.parse(readFileSync(FIXTURE, 'utf8'));

  now.mockRestore();
  if (process.env.UPDATE) writeFileSync(FIXTURE, `${JSON.stringify({ ...fixture, controls: recorded })}\n`);
  expect(JSON.parse(readFileSync(FIXTURE, 'utf8')).controls).toEqual(JSON.parse(JSON.stringify(recorded)));
});
