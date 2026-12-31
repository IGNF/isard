/** The labels of a vector basemap as its buildings are shown and hidden: on the roofs or on the ground, the map still */
import { expect, test } from 'bun:test';
import type { FakeEngine } from '../../shared/fakes.ts';
import { mapHarness } from '../../shared/map-harness.ts';

const { create } = await mapHarness();
const { VectorTiles } = await import('../../../src/cartography/vectortiles.ts');

const layer = (id: string, type: string, more: object = {}) => ({
  id,
  type,
  source: 'planet',
  'source-layer': id,
  ...more,
});
const STYLE = {
  version: 8,
  sources: { planet: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}.pbf'] } },
  layers: [
    layer('road', 'line'),
    layer('building', 'fill-extrusion', { paint: { 'fill-extrusion-height': 10 } }),
    layer('place', 'symbol', { layout: { 'text-field': '{name}' } }),
  ],
};
const settled = () => new Promise((resolve) => setTimeout(resolve, 20));

/** A map with the style's vector tiles, and what its engine was last told of labels */
const basemap = async () => {
  const { map, engine } = await create();

  return { map, engine, tiles: new VectorTiles(map, { style: STYLE as never }) };
};
/** Whether the labels of symbol layer `id` stand on the roofs, as the engine was last told (`setSymbolLayer`) */
const onRoofs = (engine: FakeEngine, id: number) =>
  engine
    .args('setSymbolLayer')
    .filter(([told]) => told === id)
    .at(-1)?.[6];
/** How many times the labels' style was sent to tiles already streamed */
const sent = (engine: FakeEngine) => engine.args('setVectorTileLabelStyle').length;

test('its buildings hidden, then shown, on a still map: the labels go down to the ground, then up again', async () => {
  const { engine, tiles } = await basemap();
  const vectors = tiles.vectors();
  const labels = tiles.labels();

  await settled();
  expect(onRoofs(engine, labels.id)).toBe(true);
  expect(sent(engine)).toBe(1);

  vectors.setLayoutProperty('building', 'visibility', 'none');
  await settled();
  expect(onRoofs(engine, labels.id)).toBe(false);
  expect(sent(engine)).toBe(2);

  // Back to its default
  vectors.setLayoutProperty('building', 'visibility', null);
  await settled();
  expect(onRoofs(engine, labels.id)).toBe(true);
  expect(sent(engine)).toBe(3);
});

test('the whole vector layer hidden: no label stays at the height of a roof that is not there', async () => {
  const { engine, tiles } = await basemap();
  const vectors = tiles.vectors();
  const labels = tiles.labels();

  await settled();
  vectors.setVisible(false);
  await settled();
  expect(onRoofs(engine, labels.id)).toBe(false);
  vectors.setVisible(true);
  await settled();
  expect(onRoofs(engine, labels.id)).toBe(true);
});

test('buildings added after the labels, then removed: the labels follow, in tiles of their own', async () => {
  const { engine, tiles } = await basemap();
  const labels = tiles.labels();

  await settled();
  expect(onRoofs(engine, labels.id)).toBe(false);
  // Theirs alone
  expect(engine.args('addVectorTiles')).toHaveLength(1);

  const vectors = tiles.vectors();

  await settled();
  expect(onRoofs(engine, labels.id)).toBe(true);
  vectors.remove();
  await settled();
  expect(onRoofs(engine, labels.id)).toBe(false);
  expect(engine.args('addVectorTiles')).toHaveLength(2);
});

test('the layer whose tiles bring the labels removed: tiles of their own bring them, on the ground', async () => {
  const { engine, tiles } = await basemap();
  const vectors = tiles.vectors();
  const labels = tiles.labels();

  await settled();
  expect(engine.args('addVectorTiles')).toHaveLength(1);
  vectors.remove();
  await settled();
  expect(engine.args('addVectorTiles')).toHaveLength(2);
  expect(onRoofs(engine, labels.id)).toBe(false);
  labels.remove();
  expect(engine.args('removeLayer')).toHaveLength(3);
});

test('nothing sent again when no building appears or goes: a color, a filter, the camera stopped', async () => {
  const { map, engine, tiles } = await basemap();
  const vectors = tiles.vectors();

  tiles.labels();
  await settled();
  vectors.setPaintProperty('building', 'fill-extrusion-color', '#fff');
  vectors.setFilter('building', ['==', ['get', 'kind'], 'house']);
  vectors.setLayoutProperty('road', 'visibility', 'none');
  map.emit('moveend', map.getCamera());
  await settled();
  expect(sent(engine)).toBe(1);
});

test('`occluded` given: kept whatever the buildings do', async () => {
  const { engine, tiles } = await basemap();
  const vectors = tiles.vectors();
  const labels = tiles.labels({ occluded: true });

  await settled();
  vectors.setVisible(false);
  await settled();
  expect(onRoofs(engine, labels.id)).toBe(true);
  expect(sent(engine)).toBe(1);
});

test('two sets of labels: the second in tiles of its own, both following the buildings', async () => {
  const { engine, tiles } = await basemap();
  const vectors = tiles.vectors();
  const [first, second] = [tiles.labels(), tiles.labels()];

  await settled();
  expect(engine.args('addVectorTiles')).toHaveLength(2);
  vectors.setLayoutProperty('building', 'visibility', 'none');
  await settled();
  expect([first, second].map(({ id }) => onRoofs(engine, id))).toEqual([false, false]);
});
