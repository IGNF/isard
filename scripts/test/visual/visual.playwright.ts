/**
 * The visual tests as Playwright tests: a test per case of `cases.ts` (an example, a view of it, another version of
 * it), drawn by `draw.ts` in the worker's own headless Chrome (the pinned chrome-headless-shell, SwiftShader), its
 * requests answered from the fixtures (`fixtures.ts`), its map's canvas compared with
 * `tests/visual/baseline/<example>.png` by pixelmatch (`compare.ts`).
 *
 * A failure attaches `<name>-expected.png`, `<name>-actual.png` and `<name>-diff.png` (written in the test's folder
 * of tests/visual/out): the HTML report shows them as an image diff (side by side, slider). Each test carries its
 * network as annotations (requests and megabytes from the fixtures, the pixels apart) and its warnings, which do not
 * fail it (requests without fixture, page errors, a page not done in time).
 *
 * Run by `bun run test:visual` (scripts/test/visual.ts), or directly by `bunx --bun playwright test` (Bun: the fixtures and
 * the server use its APIs).
 */
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type Browser, test as base, chromium, expect, type TestInfo } from '@playwright/test';
import { testChrome } from '../../shared/chrome.ts';
import { megabytes } from '../../shared/stats.ts';
import { type Case, casesToRun, HEIGHT, WIDTH } from './cases.ts';
import { compare, MAX_DIFF, percent } from './compare.ts';
import { type Drawn, draw } from './draw.ts';
import { fixtures, intercept, type Traffic } from './fixtures.ts';
import { baselines, fixturesDir, only, pythonStates, record, root, update } from './options.ts';
import { serveTests } from './server.ts';

/** The recorded network, read once per worker (a recording runs one worker: the manifest it saves holds everything) */
const store = fixtures(fixturesDir, record);

/** Each worker's own server, Chrome and interception: one case at a time in each */
const test = base.extend<object, { visual: { browser: Browser; origin: string; traffic: Traffic } }>({
  visual: [
    // biome-ignore lint/correctness/noEmptyPattern: Playwright's fixtures take their dependencies destructured
    async ({}, use) => {
      const { origin, stop } = serveTests();
      const browser = await chromium.launch({
        executablePath: await testChrome(),
        headless: true,
        args: [
          // WebGPU on SwiftShader's adapter (Dawn's, on the CPU): the headless shell gives none without it
          '--enable-unsafe-webgpu',
          // Linux: Dawn on SwiftShader's Vulkan, the one the canvas is composited with. Without it, the device is
          // lost at the first frame shown in a canvas ("A valid external Instance reference no longer exists."), the
          // map made again and lost again, never drawn
          ...(process.platform === 'linux' ? ['--enable-features=Vulkan', '--use-vulkan=swiftshader'] : []),
          '--use-angle=swiftshader',
          '--enable-unsafe-swiftshader',
          '--ignore-gpu-blocklist',
          '--no-sandbox',
          '--hide-scrollbars',
          '--font-render-hinting=none',
          `--window-size=${WIDTH},${HEIGHT}`,
        ],
      });
      const traffic = await intercept(browser, origin, join(root, 'packages/typescript/dist'), store);

      await use({ browser, origin, traffic });
      await browser.close();
      stop();
      // Recording rewrites the set: without a name, the fixtures no request asked for are removed
      if (record) store.save(only.length === 0);
    },
    { scope: 'worker' },
  ],
});

/** What a case's run is worth knowing without failing it: in the report, and in the summary (summary.ts) */
const annotate = (info: TestInfo, drawn: Drawn, traffic: Traffic) => {
  const missing = [...traffic.missing];
  const warnings = [
    drawn.timedOut ? 'not done in time: taken as it was' : '',
    missing.length ? `${missing.length} requests without fixture, answered 404 (${missing[0]?.slice(0, 120)})` : '',
    drawn.errors.length ? `page error: ${drawn.errors[0]}` : '',
  ].filter(Boolean);

  info.annotations.push(
    { type: 'network', description: `${traffic.requests} requests, ${megabytes(traffic.bytes)} from the fixtures` },
    ...warnings.map((description) => ({ type: 'warning', description })),
    // Every URL, for the CI's warning (fixtures to record if it keeps coming back)
    ...(missing.length ? [{ type: 'without fixture', description: missing.join(' ') }] : []),
  );
};

/** A picture written in the test's folder and attached under `name`: the report pairs -expected, -actual, -diff */
const attach = async (info: TestInfo, name: string, body: Buffer) => {
  const path = info.outputPath(name);

  writeFileSync(path, body);
  await info.attach(name, { path, contentType: 'image/png' });
};

const run = async (c: Case, visual: { browser: Browser; origin: string; traffic: Traffic }, info: TestInfo) => {
  test.skip(
    c.variant === 'python' && !existsSync(join(pythonStates, `${c.base}.json`)),
    'its Python state not made (uv?)',
  );

  const drawn = await draw(visual.browser, visual.traffic, visual.origin, c);
  const baseline = join(baselines, `${c.base}.png`);

  annotate(info, drawn, visual.traffic);
  // Only when asked (--update, --record); a version never writes its example's baseline
  if (update) {
    if (!c.variant) writeFileSync(baseline, drawn.shot);
    info.annotations.push({ type: 'update', description: c.variant ? 'drawn, not compared' : 'baseline written' });

    return;
  }
  if (!existsSync(baseline)) {
    await attach(info, `${c.name}-actual.png`, drawn.shot);
    throw new Error(`no baseline ${baseline}: write it with --update`);
  }

  const expected = readFileSync(baseline);
  const { apart, diff } = compare(expected, drawn.shot);

  info.annotations.push({ type: 'apart', description: `${percent(apart)} of the pixels` });
  if (apart > MAX_DIFF) {
    await attach(info, `${c.name}-expected.png`, expected);
    await attach(info, `${c.name}-actual.png`, drawn.shot);
    if (diff) await attach(info, `${c.name}-diff.png`, diff);
  }
  expect.soft(drawn.leaked, 'requests off its closed network').toEqual([]);
  expect.soft(drawn.refused, 'refused by its Content Security Policy').toEqual([]);
  expect(
    apart,
    `${percent(apart)} of the pixels differ from ${c.base}.png (at most ${percent(MAX_DIFF)})`,
  ).toBeLessThanOrEqual(MAX_DIFF);
};

casesToRun(root, only).forEach((c) => {
  test(c.name, ({ visual }, info) => run(c, visual, info));
});
