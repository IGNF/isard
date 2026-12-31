/** `bun run perf:crates`'s verdicts and its report, on times as Criterion gives them */
import { describe, expect, test } from 'bun:test';
import { compareAll, markdown, type Time } from './crates-against-main.ts';

/** A benchmark's runs on both sides */
const times = (bench: string, main: number[], branch: number[]): Time[] => [
  ...main.map((ns): Time => ({ side: 'main', bench, ns })),
  ...branch.map((ns): Time => ({ side: 'branch', bench, ns })),
];

const verdict = (main: number[], branch: number[]) => compareAll(times('mvt: a tile', main, branch))[0]?.verdict;

describe('compareAll', () => {
  test('slower when every run of the branch is, by more than the threshold', () => {
    expect(verdict([100, 104, 102], [120, 125, 122])).toBe('SLOWER');
  });

  test('the same under the threshold, however steady the runs', () => {
    expect(verdict([100, 100, 100], [108, 108, 108])).toBe('same');
  });

  test('the same when a run of main was as slow as the branch', () => {
    expect(verdict([100, 130, 102], [120, 125, 122])).toBe('same');
  });

  test('one disturbed run of the branch does not make it slower', () => {
    expect(verdict([100, 104, 102], [101, 180, 103])).toBe('same');
  });

  test('faster when every run of the branch is, by more than the threshold', () => {
    expect(verdict([120, 125, 122], [100, 104, 102])).toBe('faster');
  });

  test('a benchmark of one side only is named so', () => {
    expect(verdict([], [100])).toBe('only on the branch');
    expect(verdict([100], [])).toBe('only on main');
  });
});

describe('markdown', () => {
  const nothing = { rows: [], unchanged: [], failed: [], reports: '' };

  test('names the slower benchmark, its times and its change', () => {
    const rows = compareAll([...times('mvt: a tile', [2e6], [3e6]), ...times('styles: a city', [500], [500])]);
    const report = markdown({ ...nothing, rows });

    expect(report).toContain('**1 of 2 benchmarks slower**');
    expect(report).toContain('| mvt: a tile | 2.00 ms | 3.00 ms | +50.0 % | SLOWER |');
    expect(report).toContain('| styles: a city | 500.0 ns | 500.0 ns | 0.0 % | same |');
  });

  test('says which benchmarks were not run, and which stopped', () => {
    const report = markdown({ ...nothing, unchanged: ['mvt', 'labels'], failed: ['styles (main)'] });

    expect(report).toContain('Not run, their program the same on both sides: mvt, labels.');
    expect(report).toContain('**Stopped on an error**: styles (main).');
  });

  test('does not say that nothing is slower when nothing was timed', () => {
    const stopped = markdown({ ...nothing, failed: ['styles (main)', 'styles (branch)'] });

    expect(stopped).toContain('**Nothing was compared.**');
    expect(stopped).not.toContain('No benchmark slower');
    expect(markdown({ ...nothing, unchanged: ['mvt'] })).toContain('No benchmark changed.');
  });

  test('says beside the times that some benchmarks stopped', () => {
    const rows = compareAll(times('mvt: a tile', [2e6], [2e6]));

    expect(markdown({ ...nothing, rows, failed: ['styles (main)'] })).toContain('(1 run), **but some stopped**.');
  });

  test('shows how the tiles and the draws differ', () => {
    expect(markdown(nothing)).toContain('print the same');
    expect(markdown({ ...nothing, reports: '-52 tiles\n+60 tiles\n' })).toContain('```diff\n-52 tiles\n+60 tiles\n```');
  });
});
