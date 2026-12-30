/** The examples' catalog against the repository: every example in it once, with its page; the index written from it */
import { describe, expect, test } from 'bun:test';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ACTIONS, STEPS } from '../../docs/.vitepress/theme/example-calls.ts';
import calls from '../../docs/examples/calls.json';
import { CATEGORIES, EXAMPLES } from '../../docs/examples/catalog.ts';
import { INDEX, indexHtml, README, readme } from './examples-index.ts';

const root = join(import.meta.dir, '../..');
/** The folders of `examples/` that are not examples: the versions, the shared files, the build, the scratch pages */
const NOT_EXAMPLES = new Set(['dist', 'shared', 'react', 'python', 'element', 'node_modules']);
/** Examples kept out of the gallery: the diagnostics page, a tool linked from the examples' introduction */
const UNLISTED = new Set(['diagnostics']);

describe('the examples catalog', () => {
  const slugs = EXAMPLES.map((e) => e.slug);

  test('every example folder once, and no other', () => {
    const folders = readdirSync(join(root, 'examples'), { withFileTypes: true })
      .filter((e) => e.isDirectory() && !NOT_EXAMPLES.has(e.name) && !e.name.startsWith('zz-'))
      .filter((e) => existsSync(join(root, 'examples', e.name, 'main.ts')))
      .map((e) => e.name)
      .filter((name) => !UNLISTED.has(name));

    expect(new Set(slugs).size).toBe(slugs.length);
    expect([...slugs].filter((s) => s !== 'stops').sort()).toEqual(folders.sort());
  });

  test('each with its page of the documentation and a known category', () => {
    EXAMPLES.forEach(({ slug, category, description }) => {
      expect(existsSync(join(root, 'docs/examples', `${slug}.md`))).toBe(true);
      expect(CATEGORIES).toContain(category);
      expect(description.length).toBeGreaterThan(0);
    });
  });

  test('what each calls is said in words on its page', () => {
    const called = [...new Set(Object.values(calls).flatMap(({ api }) => api))];

    expect(called.filter((name) => !(name in ACTIONS && name in STEPS))).toEqual([]);
  });

  test("the examples' index and README written from it (bun run docs:examples)", () => {
    expect(readFileSync(INDEX, 'utf8')).toBe(indexHtml());

    const current = readFileSync(README, 'utf8');

    expect(current).toBe(readme(current));
  });
});
