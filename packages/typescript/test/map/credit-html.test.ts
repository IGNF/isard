/** The credits' HTML, often a server's: their links kept, nothing that runs in the page */
import { afterAll, expect, test } from 'bun:test';
import { nodesOfCredits } from '../../src/map/credit-html.ts';
import { domGlobals, type FakeElement, Frames, setGlobals, textOf } from '../shared/fakes.ts';

afterAll(setGlobals(domGlobals(new Frames())));

/** The nodes of a credit written again as HTML */
const written = (node: FakeElement): string => {
  if (node.localName === '#text') return node.textContent;

  const attributes = [...node.attributes].map(([name, value]) => ` ${name}="${value}"`).join('');

  return `<${node.localName}${attributes}>${node.children.map(written).join('')}</${node.localName}>`;
};
const nodes = (html: string) => nodesOfCredits([html]) as unknown as FakeElement[];
const cleaned = (html: string) => nodes(html).map(written).join('');

test('a link is kept, opening in a new tab; the text around it too', () => {
  expect(cleaned('© <a href="https://www.ign.fr/">IGN</a>, 2026')).toBe(
    '© <a href="https://www.ign.fr/" target="_blank" rel="noopener noreferrer">IGN</a>, 2026',
  );
  expect(cleaned('<b class="x">NASA</b>')).toBe('<b class="x">NASA</b>');
});

test('scripts, frames, styles and forms are left out, with what they hold', () => {
  expect(cleaned('OSM<script>steal()</script><iframe src="https://x"></iframe><style>*{}</style>')).toBe('OSM');
  expect(cleaned('<form><b>no</b></form><svg><a>no</a></svg>IGN')).toBe('IGN');
});

test("an element's handlers and styles are left out", () => {
  expect(cleaned('<img src="https://x/logo.png" onerror="steal()" style="position:fixed">')).toBe(
    '<img src="https://x/logo.png"></img>',
  );
});

test('a link that runs a script leads nowhere; one of the page is kept', () => {
  const href = (html: string) => nodes(html)[0]?.getAttribute('href');

  expect(href('<a href="javascript:steal()">x</a>')).toBeNull();
  expect(href('<a href=" java\nscript:steal()">x</a>')).toBeNull();
  expect(href('<a href="data:text/html,x">x</a>')).toBeNull();
  expect(href('<a href="/credits">x</a>')).toBe('/credits');
  expect(href('<a href="mailto:a@b.example">x</a>')).toBe('mailto:a@b.example');
  expect(nodes('<a href="javascript:steal()">OSM</a>').map(textOf)).toEqual(['OSM']);
});

test('a tag left open in a credit does not take in the next ones', () => {
  const shown = nodesOfCredits(['<font>OSM', '<a href="https://osm.example">OSM', 'IGN']) as unknown as FakeElement[];

  expect(shown.map(written).join('')).toBe(
    ' | <a href="https://osm.example" target="_blank" rel="noopener noreferrer">OSM</a> | IGN',
  );
});
