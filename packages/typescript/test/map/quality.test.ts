/** 'auto' quality: a level lower once the frames of a move stay slow, never higher by itself */
import { expect, test } from 'bun:test';
import { QUALITY, QualityWatch, qualitySettings } from '../../src/map/quality.ts';
import type { Quality } from '../../src/types.ts';
import { setGlobals } from '../shared/fakes.ts';

/** `count` frames `every` ms apart from `start`, the map moving or not; the time after them */
const frames = (
  watch: QualityWatch,
  start: number,
  count: number,
  every: number,
  moving = true,
  interval = 0,
): number => {
  Array.from({ length: count }, (_, i) => start + i * every).forEach((t) => {
    watch.frame(t, moving, interval);
  });

  return start + count * every;
};

test('slow frames while moving step down a level, then the next once settled; never under low', () => {
  const steps: Quality[] = [];
  const watch = new QualityWatch('high', (level) => steps.push(level));

  // Smooth: 60 frames a second
  let t = frames(watch, 0, 200, 16.7);

  expect(steps).toEqual([]);
  // 30 a second: medium
  t = frames(watch, t, 100, 33);
  expect(steps).toEqual(['medium']);
  // Judged again only once settled (3 s), then low
  t = frames(watch, t, 300, 33);
  expect(steps).toEqual(['medium', 'low']);
  frames(watch, t, 600, 33);
  expect(steps).toEqual(['medium', 'low']);
});

test('a very slow device, its frames far apart: a level lower within seconds all the same', () => {
  const steps: Quality[] = [];
  const watch = new QualityWatch('high', (level) => steps.push(level));

  // Five frames a second: two seconds of a move are ten frames
  frames(watch, 0, 12, 200);
  expect(steps).toEqual(['medium']);
});

test('a map capped at 30 frames a second (`targetFrameRate`) is not stepped down for keeping to it, but under it', () => {
  const steps: Quality[] = [];
  const watch = new QualityWatch('high', (level) => steps.push(level));

  const t = frames(watch, 0, 200, 1000 / 30, true, 1000 / 30);

  expect(steps).toEqual([]);
  // 15 a second
  frames(watch, t, 100, 1000 / 15, true, 1000 / 30);
  expect(steps).toEqual(['medium']);
});

test('slow frames of a still map (a load) or far apart (no move) do not count', () => {
  const steps: Quality[] = [];
  const watch = new QualityWatch('high', (level) => steps.push(level));

  frames(watch, 0, 300, 40, false);
  frames(watch, 20_000, 300, 800);
  expect(steps).toEqual([]);
});

test('each level draws less: fewer pixels, no shadows at low, coarser 3D Tiles', () => {
  expect(QUALITY.high.pixelRatio).toBeGreaterThan(QUALITY.medium.pixelRatio);
  expect(QUALITY.medium.pixelRatio).toBeGreaterThan(QUALITY.low.pixelRatio);
  expect([QUALITY.high.shadows, QUALITY.low.shadows]).toEqual([true, false]);
  expect(QUALITY.low.errorScale).toBeGreaterThan(QUALITY.medium.errorScale);
});

test("on a touch screen, the workers and their decoded tiles capped at medium's, the pixels and shadows kept", () => {
  const touch = (coarse: boolean) =>
    setGlobals({ matchMedia: (query: string) => ({ matches: coarse && query.includes('coarse') }) });
  let restore = touch(true);

  expect(qualitySettings('high')).toEqual({ ...QUALITY.high, workers: 2, cachedMegabytes: 64 });
  expect(qualitySettings('low')).toEqual(QUALITY.low);
  restore();
  restore = touch(false);
  expect(qualitySettings('high')).toEqual(QUALITY.high);
  restore();
});
