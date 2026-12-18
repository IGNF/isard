/**
 * The examples' own index written from the catalog (`docs/examples/catalog.ts`): `examples/index.html` (the page the
 * examples' server and the site's `live/` open on) and the tables of `examples/README.md`, between its introduction
 * and its mobile apps. `bun run docs:examples` writes them; the tests check they are written (scripts/docs/examples.test.ts).
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { CATEGORIES, EXAMPLES, type Example } from '../../docs/examples/catalog.ts';

const root = join(import.meta.dir, '../..');
export const INDEX = join(root, 'examples/index.html');
export const README = join(root, 'examples/README.md');

/** An example's folder in `examples/`: the React one for the React-only example */
const folderOf = (slug: string): string => (slug === 'stops' ? 'react/stops' : slug);
const groups = CATEGORIES.map((category) => ({
  category,
  examples: EXAMPLES.filter((e) => e.category === category),
})).filter((g) => g.examples.length > 0);

const escapeHtml = (text: string): string =>
  text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
/** A description's code spans as HTML */
const html = (text: string): string => escapeHtml(text).replace(/`([^`]+)`/g, '<code>$1</code>');
const item = ({ slug, title, description }: Example) =>
  `      <li><a href="${folderOf(slug)}/">${escapeHtml(title)}</a>: ${html(description)}</li>`;

/** `examples/index.html` */
export const indexHtml = (): string => `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>Examples · Isard</title>
    <style>
      body { margin: 40px auto; max-width: 640px; font: 15px/1.5 system-ui, sans-serif; color: #1d2433; padding: 0 16px; }
      a { color: #2f5fd0; }
      li { margin: 6px 0; }
      h2 { font-size: 17px; margin: 28px 0 8px; }
    </style>
  </head>
  <body>
    <!-- Written by \`bun run docs:examples\` from docs/examples/catalog.ts -->
    <h1>Isard examples</h1>
${groups
  .map(
    ({ category, examples }) =>
      `    <h2>${escapeHtml(category)}</h2>\n    <ul>\n${examples.map(item).join('\n')}\n    </ul>`,
  )
  .join('\n')}
  </body>
</html>
`;

/** The README's tables, from its first category to its last */
export const readmeTables = (): string =>
  groups
    .map(
      ({ category, examples }) =>
        `## ${category}\n\n| Example | Shows |\n|---|---|\n${examples
          .map(
            ({ slug, title, description }) =>
              `| [${title}](${folderOf(slug)}/main.ts${slug === 'stops' ? 'x' : ''}) | ${description} |`,
          )
          .join('\n')}\n`,
    )
    .join('\n');

/** The README with its tables written in */
export const readme = (current: string): string => {
  const start = current.indexOf(`## ${CATEGORIES[0]}`);
  const end = current.indexOf('`bun run dev` at the root');

  if (start < 0 || end < 0)
    throw new Error('examples/README.md: its first category or its closing paragraph not found');

  return `${current.slice(0, start)}${readmeTables()}\n${current.slice(end)}`;
};

if (import.meta.main) {
  writeFileSync(INDEX, indexHtml());
  writeFileSync(README, readme(readFileSync(README, 'utf8')));
  console.log(`${EXAMPLES.length} examples written in examples/index.html and examples/README.md`);
}
