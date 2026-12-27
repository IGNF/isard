/** What the lint takes for a bare `fetch` */
import { expect, test } from 'bun:test';
import { bareFetches } from './bare-fetch.ts';

test("the page's fetch is found by any of its names, on its line", () => {
  expect(bareFetches('const a = 1;\nawait fetch(url);')).toEqual([2]);
  expect(bareFetches('return globalThis.fetch(url);')).toEqual([1]);
  expect(bareFetches('return window.fetch (url);')).toEqual([1]);
});

test("another name, another object's method and a comment are not one", () => {
  expect(bareFetches('prefetch(url);\ncache.fetch(url);\nfetchOk(url);\n// fetch(url)\n * fetch(url)')).toEqual([]);
});
