/** `bun run perf:main`'s reading of the measures and its verdicts, on outputs as `perf.ts` and `profile.ts` print them */
import { describe, expect, test } from 'bun:test';
import {
  busyProcesses,
  compare,
  compareAll,
  conclusion,
  loadThreshold,
  lowBattery,
  markdownTable,
  metricOf,
  parsePerf,
  parseProfile,
  type Sample,
  textTable,
} from './against-main.ts';

/** Two examples of `bun run perf`, the streets' wind zoomed out too, Bun's own line before them */
const PERF = `$ bun scripts/perf/perf.ts vector-3d wind-streets
vector-3d              58 fps p95  20.1 ms max   48 ms long tasks   2 (130 ms) heap 85 MB draws/frame 0 main thread 6.2 ms/frame
                     left alone 3 s: frames drawn 0
wind-streets           60 fps p95  17.4 ms max   33 ms long tasks   0 (0 ms) heap 23 MB buffers 64 MB draws/frame 0 main thread 4.8 ms/frame
                     left alone 3 s: frames drawn 180, zoomed out 0
`;

/** A features' page (its label holds a space), a report line between its drag and its idle lines */
const FEATURES = `fills geojson        added in  1830 ms, first frame   410 ms, data 120 MB, layer 38 MB (JS heap)
fills geojson          31 fps p95  45.0 ms max  120 ms long tasks  12 (900 ms) heap 410 MB draws/frame 0 main thread 22.5 ms/frame
                     last third 30 fps p95 44.0 ms; report {"ms":6010}
                     left alone 3 s: frames drawn 2
`;

/** `bun run profile vector-3d --parts`, through WebGPU; then a page without GPU timing */
const PROFILE = `vector-3d
  phase       fps  drawn   frame p50/p95 ms   draws  programs  textures  state   CPU p50/p95 ms  GPU p50/p95 ms  GPU ms/s
  pan          60     60       16.7/18.2         0        0         0      0         2.1/3.4         4.0/5.1       240
  zoom out     59     59       16.7/19.0         0        0         0      0         2.6/4.0         4.4/6.0       260
  GPU by part, mean ms: vector tiles roads 1.8, ground 1.1
    pan: vector tiles roads 1.7, ground 1.0
globe (no GPU timing: no timestamp-query)
  phase       fps  drawn   frame p50/p95 ms   draws  programs  textures  state   CPU p50/p95 ms  GPU p50/p95 ms  GPU ms/s
  pan          60     60       16.7/17.1        35        9        20    140         1.2/1.9               –         0
`;

const value = (samples: Sample[], example: string, metric: string) =>
  samples.find((s) => s.example === example && s.metric === metric)?.value;

describe('parsePerf', () => {
  test('reads every number of the drag and of the idle line, per example', () => {
    const samples = parsePerf(PERF);

    expect(value(samples, 'vector-3d', 'fps')).toBe(58);
    expect(value(samples, 'vector-3d', 'frame p95')).toBe(20.1);
    expect(value(samples, 'vector-3d', 'worst frame')).toBe(48);
    expect(value(samples, 'vector-3d', 'long tasks')).toBe(2);
    expect(value(samples, 'vector-3d', 'long tasks time')).toBe(130);
    expect(value(samples, 'vector-3d', 'heap')).toBe(85);
    expect(value(samples, 'vector-3d', 'draws/frame')).toBe(0);
    expect(value(samples, 'vector-3d', 'main thread')).toBe(6.2);
    expect(value(samples, 'vector-3d', 'frames left alone')).toBe(0);
    expect(value(samples, 'vector-3d', 'frames zoomed out')).toBeUndefined();
    expect(value(samples, 'vector-3d', 'buffers')).toBeUndefined();
    expect(value(samples, 'wind-streets', 'heap')).toBe(23);
    expect(value(samples, 'wind-streets', 'buffers')).toBe(64);
    expect(value(samples, 'wind-streets', 'frames left alone')).toBe(180);
    expect(value(samples, 'wind-streets', 'frames zoomed out')).toBe(0);
    expect(samples).toHaveLength(9 + 11);
  });

  test('a label with a space, a report line before the idle one', () => {
    const samples = parsePerf(FEATURES);

    expect(value(samples, 'fills geojson', 'main thread')).toBe(22.5);
    expect(value(samples, 'fills geojson', 'frames left alone')).toBe(2);
  });

  test('nothing from an output without measures', () => {
    expect(parsePerf('Not built: vector-3d (bun run build)\n')).toEqual([]);
  });
});

describe('parseProfile', () => {
  test("each phase's CPU and GPU medians, per page; no GPU without timestamps", () => {
    const samples = parseProfile(PROFILE);

    expect(value(samples, 'vector-3d', 'pan CPU p50')).toBe(2.1);
    expect(value(samples, 'vector-3d', 'pan GPU p50')).toBe(4);
    expect(value(samples, 'vector-3d', 'zoom out CPU p50')).toBe(2.6);
    expect(value(samples, 'globe', 'pan CPU p50')).toBe(1.2);
    expect(value(samples, 'globe', 'pan GPU p50')).toBeUndefined();
    expect(samples).toHaveLength(5);
  });
});

describe('compare', () => {
  const mainThread = metricOf('main thread');

  test('within noise under the floor, with a single run', () => {
    expect(compare('a', mainThread, [6.2], [6.6]).verdict).toBe('within noise');
  });

  test("WORSE beyond the floor in the metric's bad direction", () => {
    const row = compare('a', mainThread, [6.2, 6.3], [7.4, 7.5]);

    expect(row.verdict).toBe('WORSE');
    expect(row.diff).toBeCloseTo(1.2);
  });

  test('the runs spread widens the noise', () => {
    expect(compare('a', mainThread, [6, 6.9], [7.1, 7.2]).verdict).toBe('within noise');
  });

  test('a difference hidden by one disturbed run is not decided', () => {
    const row = compare('a', mainThread, [5, 7], [7.2, 7.3]);

    expect(row.verdict).toBe('not decided');
    expect(conclusion([row])).toBe('no path slower, 1 not decided: run again with more --runs');
  });

  test('fewer fps is worse, more is better', () => {
    expect(compare('a', metricOf('fps'), [60, 60], [50, 51]).verdict).toBe('WORSE');
    expect(compare('a', metricOf('fps'), [40, 41], [55, 56]).verdict).toBe('better');
  });

  test('the medians: of three runs the middle one', () => {
    const row = compare('a', metricOf('heap'), [80, 200, 85], [90, 88, 87]);

    expect([row.main, row.branch]).toEqual([85, 88]);
  });

  test('a profile phase is lower-is-better, a few tenths of noise', () => {
    expect(compare('a', metricOf('pan GPU p50'), [4], [4.5]).verdict).toBe('WORSE');
  });

  test('measured on one side only', () => {
    expect(compare('new', mainThread, [], [3]).verdict).toBe('only on the branch');
    expect(compare('gone', mainThread, [3], []).verdict).toBe('only on main');
  });
});

describe('the table and its conclusion', () => {
  const slower = PERF.replace('main thread 6.2', 'main thread 7.9').replace('58 fps', '59 fps');
  const rows = compareAll([...parsePerf(PERF), ...parsePerf(PERF)], [...parsePerf(slower), ...parsePerf(slower)]);

  test('a slower path named with its difference and noise', () => {
    expect(conclusion(rows)).toBe('slower: vector-3d main thread +1.7 ms/frame beyond noise (0.5)');
  });

  test('no path slower', () => {
    expect(conclusion(compareAll(parsePerf(PERF), parsePerf(PERF)))).toBe('no path slower');
  });

  test('nothing measured, or a side without an example, is said and never "no path slower" alone', () => {
    const one = parsePerf(PERF).filter((s) => s.example === 'vector-3d');

    expect(conclusion([])).toBe('nothing measured: no number read from the outputs');
    expect(conclusion(compareAll(parsePerf(PERF), one))).toBe(
      'no path slower; not compared: wind-streets (not on the branch)',
    );
    expect(conclusion(compareAll(one, parsePerf(PERF)))).toBe(
      'no path slower; not compared: wind-streets (not on main)',
    );
  });

  test('aligned, and in Markdown', () => {
    const text = textTable(rows).split('\n');

    expect(text[0]).toMatch(/^example\s+metric\s+main\s+branch\s+diff\s+noise\s+verdict$/);
    expect(text.find((l) => l.includes('main thread'))).toMatch(
      /^vector-3d\s+main thread \(ms\/frame\)\s+6\.2\s+7\.9\s+\+1\.7\s+0\.5\s+WORSE$/,
    );
    expect(markdownTable(rows)).toContain(
      '| vector-3d | main thread (ms/frame) | 6.2 | 7.9 | +1.7 | 0.5 | **WORSE** |',
    );
  });
});

describe('busyProcesses', () => {
  const ps = `  101  48.2 /Applications/World of Warcraft/_retail_/World of Warcraft.app/Contents/MacOS/World of Warcraft
  102  97.0 /Users/k/.rustup/toolchains/stable/bin/rustc --crate-name isard_core
  103   1.1 bun scripts/perf/against-main.ts
  104   3.4 /Applications/Safari.app/Contents/MacOS/Safari
  105  22.5 /Users/k/Library/Application Support/Steam/steamapps/common/Hades/Hades.app/Contents/MacOS/Hades
  106  12.0 bun scripts/perf/perf.ts vector-3d
  107   0.0 /Applications/GeForceNOW.app/Contents/MacOS/GeForceNOWContainer.app/Contents/MacOS/GeForceNOWContainer`;

  test('the games played, the builds; this process, idle games and the rest left out', () => {
    const { builds, games } = busyProcesses(ps, 106);

    expect(games).toHaveLength(2);
    expect(games.some((g) => g.includes('GeForceNOW'))).toBe(false);
    expect(builds).toEqual(['/Users/k/.rustup/toolchains/stable/bin/rustc --crate-name isard_core']);
  });

  test('a measure waiting for the lock held here is not a build', () => {
    const measures = ['perf.ts vector-3d', 'profile.ts', 'bench.ts', 'feature-colors.ts'];
    const waiting = measures.map((script, i) => `  20${i}   0.0 bun scripts/perf/${script}`).join('\n');

    expect(busyProcesses(waiting, 1).builds).toEqual([]);
  });

  test('a shell whose text names a build is not one: the build itself has its own process', () => {
    const waiting = '  108   0.0 /bin/zsh -c until [ ! -e lock ]; do sleep 5; done; bun scripts/build/build.ts';
    const running = '  109  80.0 bun scripts/build/build.ts';

    expect(busyProcesses(waiting, 1).builds).toEqual([]);
    expect(busyProcesses(`${waiting}\n${running}`, 1).builds).toEqual(['bun scripts/build/build.ts']);
  });
});

describe('the busy threshold given (`--max-load`)', () => {
  test('a number over 0 is taken, nothing given leaves the default', () => {
    expect(loadThreshold('6.5')).toBe(6.5);
    expect(loadThreshold(undefined)).toBeUndefined();
  });

  test('what is not one is refused, no load being ever over it', () => {
    expect(['abc', '', '-1', '0'].map(loadThreshold)).toEqual([Number.NaN, Number.NaN, Number.NaN, Number.NaN]);
  });
});

describe('the power the machine runs on', () => {
  test('a battery nearly empty stops the measure; a charged one, the charger plugged in or no answer does not', () => {
    const at = (charge: number, from = 'Battery') =>
      `Now drawing from '${from} Power'\n -InternalBattery-0 (id=1)\t${charge}%; discharging; 0:23 remaining present: true\n`;

    expect(lowBattery(at(10))).toBe(true);
    expect(lowBattery(at(100))).toBe(false);
    expect(lowBattery(at(10, 'AC'))).toBe(false);
    expect(lowBattery('')).toBe(false);
  });
});
