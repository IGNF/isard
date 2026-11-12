/** The sandbox's run without its editor: imports made absolute, the page of a run, the link's code */
import { describe, expect, test } from 'bun:test';
import { absoluteImports, decodeFiles, encodeFiles, runPage } from '../docs/.vitepress/theme/sandbox/run.ts';

describe('the sandbox', () => {
  test("a module's relative imports made absolute from its file, the package's left to the import map", () => {
    const code = [
      "import { GeoMap } from 'isard';",
      "import { element } from '../shared/page.ts';",
      'import "./style.ts";',
      "const late = await import('./late.ts');",
      "export * from '../shared/clock.ts';",
    ].join('\n');
    const out = absoluteImports(code, 'https://site/live/basic/main.ts');

    expect(out).toContain("from 'isard'");
    expect(out).toContain("from 'https://site/live/shared/page.ts'");
    expect(out).toContain('import "https://site/live/basic/style.ts"');
    expect(out).toContain("import('https://site/live/basic/late.ts')");
    expect(out).toContain("from 'https://site/live/shared/clock.ts'");
  });

  test("the page of a run: its own script out, its base, the import map, then the example's script", () => {
    const page =
      '<html><head><title>A map</title><link rel="stylesheet" href="../shared/page.css" /></head><body><div id="map"></div>' +
      '<script type="module" src="../dist/basic/main.js"></script></body></html>';
    const html = runPage(page, 'https://site/live/basic/', { isard: 'https://site/sandbox/isard/index.js' }, 'x:main');

    expect(html).not.toContain('dist/basic/main.js');
    expect(html.indexOf('<base href="https://site/live/basic/">')).toBeLessThan(html.indexOf('<link'));
    expect(html).toContain('"isard":"https://site/sandbox/isard/index.js"');
    expect(html.indexOf('type="importmap"')).toBeLessThan(html.indexOf('import "x:main"'));
    expect(html).toMatch(/import "x:main";<\/script>\n<\/body>/);
  });

  test("a link's code read back as it was written", async () => {
    const files = { 'basic/main.ts': 'const zoom = 15; // é, 🗺\n'.repeat(200) };
    const code = await encodeFiles(files);

    expect(code).toMatch(/^[\w-]+$/);
    expect(code.length).toBeLessThan(400);
    expect(await decodeFiles(code)).toEqual(files);
    expect(await decodeFiles('not-a-link')).toBeUndefined();
  });
});
