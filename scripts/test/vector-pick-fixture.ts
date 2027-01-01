/**
 * The picking of vector tiles' features, characterized: `tests/fixtures/vector-pick.json` holds what `map.pickFeature`
 * answers at screen points of the `vector-3d` and `vector` examples (a building, a road, a park, water, nothing…),
 * each its style layer, source layer and properties. Written once from main's behaviour, then checked against every
 * change of the picking: the features found must stay the same.
 *
 *   bun run build && bun scripts/test/vector-pick-fixture.ts           check against the fixture
 *   bun run build && bun scripts/test/vector-pick-fixture.ts --write   write the fixture again
 *
 * The examples are drawn as the visual tests draw them (`scripts/test/visual/`: their server, their recorded network,
 * their wait until the map is done), their maps reached through `window.__isardMaps` (`__isardProfile` set before isard
 * loads).
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium } from '@playwright/test';
import { testChrome, testChromeFlags } from '../shared/chrome.ts';
import { HEIGHT, WIDTH } from './visual/cases.ts';
import { instrument, waitUntilDone } from './visual/draw.ts';
import { fixtures, intercept } from './visual/fixtures.ts';
import { fixturesDir, root } from './visual/options.ts';
import { serveTests } from './visual/server.ts';

const FIXTURE = join(root, 'tests/fixtures/vector-pick.json');

/** The screen points asked about (CSS pixels): a grid over the 640×400 canvas, its edges left out */
const POINTS: [number, number][] = [80, 200, 320, 440, 560].flatMap((x) =>
  [70, 200, 330].map((y): [number, number] => [x, y]),
);

/** The examples picked in, as the visual tests open them */
const EXAMPLES = ['vector-3d', 'vector'];

/** What a point picks: a vector tile's feature (its style layer, source layer, properties), another layer's feature
 * (its layer's class), or nothing */
type Picked = { layer: string; sourceLayer: string; properties: Record<string, unknown> } | { other: string } | null;

/** Run in the page: the first map's feature at each point, its answer waited for however long the GPU takes
 * (`pickFeature` gives up after a few frames, and SwiftShader can take longer: a request given up would read as
 * nothing there). The map's engine and `featureHit` reached as `pickFeature` reaches them */
const pickAll = async (points: [number, number][]): Promise<Picked[]> => {
  // Frames a point's answer is waited for: SwiftShader takes more than the page's `MAX_POLLS`
  const FRAMES = 1800;
  const map = Reflect.get(globalThis, '__isardMaps')[0];
  const engine = map.engine;
  const nextFrame: (run: () => void) => void = Reflect.get(globalThis, 'requestAnimationFrame');
  const picked: Picked[] = [];

  for (const point of points) {
    // The layers and their data as they are when it is asked
    const asked = map.asked();
    const id = engine.requestPick(point[0], point[1], 0, undefined);
    // Polled frame after frame, an error thrown by the engine rejecting the point instead of stopping the polls
    // unseen, the point given up after `FRAMES`
    const answer = await new Promise<{ hit?: unknown } | undefined>((resolve, reject) => {
      let frames = 0;
      const next = () => {
        try {
          const result = id ? engine.pollPick(id) : { hit: undefined };

          frames += 1;
          if (result) resolve(result);
          else if (frames > FRAMES) reject(new Error(`no answer at ${point.join(',')} after ${FRAMES} frames`));
          else nextFrame(next);
        } catch (error) {
          reject(new Error(`the engine failed at ${point.join(',')}: ${String(error)}`));
        }
      };

      nextFrame(next);
    });
    const hit = answer?.hit && map.featureHit(answer.hit, asked, point);
    const feature = hit?.feature;

    if (!hit) picked.push(null);
    else if (feature && 'layer' in feature && 'sourceLayer' in feature)
      picked.push({ layer: feature.layer, sourceLayer: feature.sourceLayer, properties: feature.properties });
    else picked.push({ other: hit.layer.constructor.name });
  }

  return picked;
};

const write = process.argv.includes('--write');
const { origin, stop } = serveTests();
const browser = await chromium.launch({
  executablePath: await testChrome(),
  headless: true,
  args: testChromeFlags(WIDTH, HEIGHT),
});
const traffic = await intercept(browser, origin, join(root, 'packages/typescript/dist'), fixtures(fixturesDir, false));
const found: Record<string, { point: [number, number]; picked: Picked }[]> = {};

for (const example of EXAMPLES) {
  const context = await browser.newContext({ viewport: { width: WIDTH, height: HEIGHT }, deviceScaleFactor: 1 });
  const page = await context.newPage();

  // What the page reports, shown when a point fails
  const logged: string[] = [];

  page.on('console', (message) => {
    if (message.type() === 'error' || message.type() === 'warning') logged.push(`${message.type()}: ${message.text()}`);
  });
  page.on('pageerror', (error) => logged.push(`page error: ${error.message}`));
  page.on('crash', () => logged.push('the page crashed'));

  await page.addInitScript(`window.__isardProfile = true; ${instrument(false)}`);
  await page.goto(`${origin}/examples/${example}/`, { waitUntil: 'load' });
  await page.waitForSelector('#map canvas');
  await waitUntilDone(page.mainFrame(), traffic, { frozen: false, ownLoop: false }, Date.now());

  const picked = await page.evaluate(pickAll, POINTS).catch((error: unknown) => {
    throw new Error(`${example}: ${String(error)}\n${logged.join('\n')}`);
  });

  found[example] = POINTS.map((point, i) => ({ point, picked: picked[i] ?? null }));
  await context.close();
}

await browser.close();
stop();

const text = `${JSON.stringify({ generator: 'scripts/test/vector-pick-fixture.ts', examples: found }, null, 2)}\n`;

if (write) {
  writeFileSync(FIXTURE, text);
  console.log(`written ${FIXTURE}`);
} else {
  const expected = JSON.parse(readFileSync(FIXTURE, 'utf8')).examples as typeof found;
  // A fixture short of an example or of a point would compare nothing there
  const short = EXAMPLES.filter((example) => expected[example]?.length !== POINTS.length).map(
    (example) => `${example}: ${expected[example]?.length ?? 0} points in the fixture, ${POINTS.length} picked`,
  );
  const wrong = EXAMPLES.flatMap((example) =>
    (expected[example] ?? []).flatMap(({ point, picked }, i) => {
      const got = found[example]?.[i]?.picked;

      return JSON.stringify(got) === JSON.stringify(picked)
        ? []
        : [`${example} ${point.join(',')}: expected ${JSON.stringify(picked)}, got ${JSON.stringify(got)}`];
    }),
  );

  const apart = [...short, ...wrong];

  if (apart.length > 0) {
    console.error(apart.join('\n'));
    process.exit(1);
  }
  console.log(`${EXAMPLES.length * POINTS.length} points picked as the fixture says`);
}
