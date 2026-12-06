/** The frames a second a map draws at most (`targetFrameRate`): the frames asked for drawn on the cap's beat only, the
 * clock stepped in those, a resize drawn at once */
import { expect, test } from 'bun:test';
import { FrameLoop } from '../../src/map/frame-loop.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, create } = await mapHarness();

/** The frames drawn by `loop` over `count` refreshes `every` ms apart, the cap's answer asked for in each */
const beats = (loop: FrameLoop, count: number, every: number): number =>
  Array.from({ length: count }, (_, i) => 1000 + i * every).filter((now) => loop.due(now)).length;

const loopOf = (rate: number | undefined): FrameLoop => {
  const loop = new FrameLoop(
    {} as ConstructorParameters<typeof FrameLoop>[0],
    {} as ConstructorParameters<typeof FrameLoop>[1],
  );

  loop.setTargetFrameRate(rate);

  return loop;
};

test('the cap drawn on the refreshes falling on its beat: 30 on 60 Hz every other, 60 on 144 Hz on average', () => {
  // Six seconds of refreshes
  expect(beats(loopOf(undefined), 360, 1000 / 60)).toBe(360);
  expect(beats(loopOf(30), 360, 1000 / 60)).toBe(180);
  expect(beats(loopOf(60), 360, 1000 / 60)).toBe(360);
  expect(beats(loopOf(60), 864, 1000 / 144)).toBeGreaterThanOrEqual(355);
  expect(beats(loopOf(60), 864, 1000 / 144)).toBeLessThanOrEqual(361);
  // None for what is not a rate
  expect(beats(loopOf(0), 60, 1000 / 60)).toBe(60);
  expect(beats(loopOf(Number.POSITIVE_INFINITY), 60, 1000 / 60)).toBe(60);
});

test('the same answer all along a page frame: the animations stepped in it and the map drawn in it agree', () => {
  const loop = loopOf(30);

  expect([loop.due(1000), loop.due(1000), loop.due(1016.7), loop.due(1016.7), loop.due(1033.3)]).toEqual([
    true,
    true,
    false,
    false,
    true,
  ]);
});

test('a map capped at 30 draws every other refresh while it moves, and nothing at rest', async () => {
  const { map, engine } = await create({ targetFrameRate: 30 });
  const drawn = () => engine.args('render').length;

  frames.flush();

  const start = drawn();
  // After the flush's time (the process's performance.now(), past 10 s in a long `bun test`): refreshes before the
  // cap's last beat would wait for it
  const later = performance.now() + 10_000;

  Array.from({ length: 60 }, (_, i) => later + (i * 1000) / 60).forEach((now) => {
    map.requestRender();
    frames.run(now);
  });
  expect(drawn() - start).toBe(30);

  // Lifted: each refresh again
  map.setTargetFrameRate(undefined);
  Array.from({ length: 60 }, (_, i) => later + 10_000 + (i * 1000) / 60).forEach((now) => {
    map.requestRender();
    frames.run(now);
  });
  expect(drawn() - start).toBe(90);
});

test("the clock steps in the frames drawn only, its time still the page's", async () => {
  const { map } = await create({ targetFrameRate: 30, time: 0 });
  const steps: number[] = [];

  frames.flush();
  map.clock.watch((time) => steps.push(time));
  map.clock.play({ speed: 1 });
  steps.length = 0;
  Array.from({ length: 6 }, (_, i) => performance.now() + 1000 + (i * 1000) / 60).forEach((now) => {
    frames.run(now);
  });
  // Six refreshes, three steps, the last one five refreshes past the first
  expect(steps.length).toBe(3);
  expect((steps[2] ?? 0) - (steps[0] ?? 0)).toBeCloseTo(4000 / 60, 0);
});

test("a flight started while the page's animation runs replaces it: the animation's setCamera would stop the flight", async () => {
  const { map, engine } = await create();
  let steps = 0;

  map.animate(() => {
    steps += 1;
    map.setCamera({ zoom: 3 });

    return true;
  });
  frames.flush();

  const before = steps;

  expect(before).toBeGreaterThan(0);
  map.flyTo({ zoom: 10 });
  engine.flight = true;
  map.requestRender();
  frames.flush();
  expect(steps).toBe(before);
});
