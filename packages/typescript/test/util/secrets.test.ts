/** The secrets of the URLs shown */
import { describe, expect, test } from 'bun:test';
import { errorWithoutSecrets, withoutSecrets } from '../../src/util/secrets.ts';

describe('withoutSecrets', () => {
  test.each([
    ['https://t/wms?SERVICE=WMS&LAYERS=a,b&key=k1', 'https://t/wms?SERVICE=WMS&LAYERS=a,b&key=…'],
    ['https://t/{z}/{x}/{y}.png?access_token=k1&x={x}', 'https://t/{z}/{x}/{y}.png?access_token=…&x={x}'],
    ['https://me:pass@t/a.json', 'https://t/a.json'],
    ['isard: /a.json?sig=k1: HTTP 403 (asked again)', 'isard: /a.json?sig=…: HTTP 403 (asked again)'],
    ['isard: https://t/a.json: HTTP 404', 'isard: https://t/a.json: HTTP 404'],
  ])('%s', (text, shown) => {
    expect(withoutSecrets(text)).toBe(shown);
  });
});

describe('errorWithoutSecrets', () => {
  test('an error without secret is itself, its stack kept', () => {
    const error = new Error('isard: https://t/a.json: HTTP 404', { cause: new Error('offline') });

    expect(errorWithoutSecrets(error)).toBe(error);
  });

  test('the secret of its cause is left out too, its name kept', () => {
    const error = new Error('no tile', { cause: new Error('https://t/a?key=k1') });

    error.name = 'TimeoutError';

    const shown = errorWithoutSecrets(error);

    expect(shown.name).toBe('TimeoutError');
    expect((shown.cause as Error).message).toBe('https://t/a?key=…');
  });
});
