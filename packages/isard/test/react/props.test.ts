/** The React components' options compared: by value for plain data, by identity for the rest */
import { expect, test } from 'bun:test';
import { propsKey } from '../../src/react/context.ts';

test('propsKey: an inline object the same by value; functions, class instances and binary data by identity', () => {
  const layers = () => true;
  const data = new Uint8Array(4);

  expect(propsKey({ colors: { crown: [0.2, 0.4, 0.1, 1] }, layers, data })).toBe(
    propsKey({ colors: { crown: [0.2, 0.4, 0.1, 1] }, layers, data }),
  );
  expect(propsKey({ colors: { crown: [0.2, 0.4, 0.1, 1] } })).not.toBe(
    propsKey({ colors: { crown: [0.3, 0.4, 0.1, 1] } }),
  );
  expect(propsKey({ layers })).not.toBe(propsKey({ layers: () => true }));
  expect(propsKey({ data })).not.toBe(propsKey({ data: new Uint8Array(4) }));
  // A function taken out: its key gone, as an option left undefined
  expect(propsKey({ minZoom: 16, onLayer: undefined })).toBe(propsKey({ minZoom: 16 }));
});
