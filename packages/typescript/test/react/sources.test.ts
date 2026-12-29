/** The sources of the React components: told apart by their key, the same thing loaded the same key; what a component
 * using one has, and when */
import { describe, expect, mock, test } from 'bun:test';
import { createElement } from 'react';
import { geojson, gpx, type Source, source, useSource, wfs, windGrids } from '../../src/react/sources.ts';
import { mounted } from '../shared/react-page.ts';

test('a source written again at each render keeps its key; another URL, box or option another key', () => {
  expect(wfs('BDTOPO_V3:batiment', [2.4, 48.8, 2.5, 48.9]).$source).toBe(
    wfs('BDTOPO_V3:batiment', [2.4, 48.8, 2.5, 48.9]).$source,
  );
  expect(wfs('BDTOPO_V3:batiment', [2.4, 48.8, 2.5, 48.9]).$source).not.toBe(
    wfs('BDTOPO_V3:batiment', [2.4, 48.8, 2.5, 49]).$source,
  );
  expect(wfs('a', [0, 0, 1, 1], { srsName: 'EPSG:2154' }).$source).not.toBe(wfs('a', [0, 0, 1, 1]).$source);
  // The same URL, another kind of file: another thing loaded
  expect(new Set([geojson('x').$source, gpx('x').$source, windGrids('x').$source]).size).toBe(3);
  expect(source('mine', async () => 1).$source).toBe('mine');
});

test("the wind's grids need the map; the others load without it", async () => {
  expect(windGrids('w.grib2').map).toBe(true);
  expect(wfs('a', [0, 0, 1, 1]).map).toBeUndefined();
  await expect(windGrids('w.grib2').load(new AbortController().signal, undefined)).rejects.toThrow('no map');
  expect(await source('mine', async () => 42).load(new AbortController().signal, undefined)).toBe(42);
});

/** A component using a source: what it had at each render goes into `had` */
const Reader = ({ of, had, onError }: ReaderProps) => {
  had.push(useSource(of, onError ? { onError } : {}));

  return null;
};

type ReaderProps = { of: Source<string> | undefined; had: unknown[]; onError?: (error: unknown) => void };

describe('useSource', () => {
  /** `Reader` on a page: what it had at its first render, and has now */
  const using = () => {
    const page = mounted();
    const had: unknown[] = [];

    return {
      give: (of: Source<string> | undefined, onError?: (error: unknown) => void) =>
        page.render(createElement(Reader, { of, had, ...(onError ? { onError } : {}) })),
      unmount: page.unmount,
      now: () => had.at(-1),
      first: () => had[0],
    };
  };

  /** A source answering when the test says, its loads counted by their signals */
  const held = (key: string) => {
    const signals: AbortSignal[] = [];
    const answers: { give: (value: string) => void; fail: (error: Error) => void }[] = [];
    const of = () =>
      source(key, (signal) => {
        signals.push(signal);

        return new Promise<string>((give, fail) => answers.push({ give, fail }));
      });

    return { of, signals, answers };
  };

  test('undefined before, then what it loads; written again at each render, it loads once', async () => {
    const reader = using();
    const load = mock(async () => 'trees');

    await reader.give(source('trees', load));
    expect(reader.first()).toBeUndefined();
    expect(reader.now()).toBe('trees');
    await reader.give(source('trees', load));
    expect(load).toHaveBeenCalledTimes(1);
    expect(reader.now()).toBe('trees');
    await reader.unmount();
  });

  test('another source: the one before given up, its value no longer there, its late answer dropped', async () => {
    const reader = using();
    const [slow, next] = [held('slow'), held('next')];

    await reader.give(slow.of());
    await reader.give(next.of());
    expect(slow.signals.map(({ aborted }) => aborted)).toEqual([true]);
    slow.answers[0]?.give('late');
    await reader.give(next.of());
    expect(reader.now()).toBeUndefined();
    next.answers[0]?.give('right');
    await reader.give(next.of());
    expect(reader.now()).toBe('right');
    // None: nothing loaded, nothing left
    await reader.give(undefined);
    expect(reader.now()).toBeUndefined();
    await reader.unmount();
  });

  test('a failure is told to `onError`, once; none once the component is gone', async () => {
    const onError = mock((_error: unknown) => undefined);
    const reader = using();
    const [failing, left] = [held('failing'), held('left')];
    const error = new Error('404');

    await reader.give(failing.of(), onError);
    failing.answers[0]?.fail(error);
    await reader.give(failing.of(), onError);
    expect(onError.mock.calls).toEqual([[error]]);
    expect(reader.now()).toBeUndefined();
    await reader.give(left.of(), onError);
    await reader.unmount();
    expect(left.signals[0]?.aborted).toBe(true);
    left.answers[0]?.fail(error);
    await Promise.resolve();
    expect(onError).toHaveBeenCalledTimes(1);
  });

  test('a source needing the map is not loaded without one', async () => {
    const reader = using();
    const load = mock(async () => 'wind');

    await reader.give({ $source: 'wind', map: true, load });
    expect(load).not.toHaveBeenCalled();
    expect(reader.now()).toBeUndefined();
    await reader.unmount();
  });
});
