/** How the lint tells a generated file from one written by hand, and where it wants each */
import { expect, test } from 'bun:test';
import { GENERATED, HEADER, SOURCES } from '../build/api/model.ts';
import { isGenerated, outOfPlace } from './generated-folder.ts';

const FACADE = `// ${HEADER}\n/** The layers */\n`;
const BY_HAND = "/** The map */\nimport { Layer } from './layers/layers.ts';\n";

test("each generator's header is known: wasm-facade's, wasm-bindgen's, the build's", () => {
  expect(isGenerated(FACADE)).toBe(true);
  expect(isGenerated('/* @ts-self-types="./isard_map.d.ts" */\n')).toBe(true);
  expect(isGenerated('/* tslint:disable */\n/* eslint-disable */\n')).toBe(true);
  expect(isGenerated('/** isard_map_bg.wasm in base64, made by scripts/build/build.ts */\n')).toBe(true);
  expect(isGenerated(BY_HAND)).toBe(false);
});

test('a header cited further down does not make a file generated', () => {
  expect(isGenerated(`${BY_HAND}${FACADE}`)).toBe(false);
});

test('a file written by hand is refused in the folder, a generated one outside it', () => {
  expect(outOfPlace(`${GENERATED}/city/tiles3d.ts`, BY_HAND)).toContain('written by hand');
  expect(outOfPlace(`${SOURCES}/city/tiles3d.api.ts`, FACADE)).toContain('a generated file outside');
});

test('each in its place passes', () => {
  expect(outOfPlace(`${GENERATED}/city/tiles3d.ts`, FACADE)).toBeUndefined();
  expect(outOfPlace(`${SOURCES}/city/tiles3d.ts`, BY_HAND)).toBeUndefined();
});
