import { expect, test } from 'bun:test';
import { DEFAULT_ISARD_URL, MILSYMBOL_URL, mapHtml } from '../src/html.ts';
import { ISARD_VERSION } from '../src/page-script.ts';

test("the page loads isard from its import map, by default the package's version on jsDelivr", () => {
  expect(DEFAULT_ISARD_URL).toBe(`https://cdn.jsdelivr.net/npm/isard@${ISARD_VERSION}/dist/index.js`);
  // Its entry points next to it, for the calls of isard's API (`invoke`)
  expect(mapHtml('https://example.org/isard/index.js')).toContain(
    JSON.stringify({
      imports: {
        isard: 'https://example.org/isard/index.js',
        'isard/geoplateforme': 'https://example.org/isard/geoplateforme.js',
        'isard/formats': 'https://example.org/isard/formats.js',
        'isard/projections': 'https://example.org/isard/projections.js',
        'isard/military': 'https://example.org/isard/military.js',
        // milsymbol, which `isard/military` draws its symbols with
        milsymbol: MILSYMBOL_URL,
      },
    }),
  );
});

test('no script of the page is closed early', () => {
  const html = mapHtml('https://example.org/</script><script>alert(1)</script>');

  expect(html).not.toContain('</script><script>alert');
});
