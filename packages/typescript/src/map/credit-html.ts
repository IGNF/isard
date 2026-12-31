/**
 * The HTML of the credits, which often comes from a server (a tileset's `attribution`): rebuilt from a list of allowed
 * elements and attributes, so that it can hold links but run nothing in the page. The lists are MapLibre's
 * (https://github.com/maplibre/maplibre-gl-js/blob/v6.23.1/src/util/dom.ts), without the attributes no credit uses.
 */

const ELEMENTS = new Set(
  (
    'a abbr b bdi bdo br cite code del div em i img ins kbd li mark ol p q s samp small span strong sub sup time u ul ' +
    'var wbr'
  ).split(' '),
);
const ATTRIBUTES = ['alt', 'class', 'dir', 'height', 'href', 'lang', 'src', 'title', 'width'];
const URL_ATTRIBUTES = ['href', 'src'];
const PROTOCOLS = ['http:', 'https:', 'mailto:'];

/** Whether a link or an image goes to the web: `javascript:` and `data:` do not. Read by the browser's own parser,
 * which skips the tabs and line breaks a comparison of texts would miss */
const isWebUrl = (url: string): boolean => {
  // Not `URL.parse`, which the oldest browsers with WebGPU do not have
  try {
    return PROTOCOLS.includes(new URL(url, 'https://page.invalid/').protocol);
  } catch {
    return false;
  }
};

/** Copies of a parsed node and of what it holds; none for an element that is not allowed */
const allowedCopies = (node: Node): Node[] => {
  if (node.nodeType === 3) return [document.createTextNode(node.textContent ?? '')];
  if (node.nodeType !== 1) return [];

  const element = node as Element;

  if (!ELEMENTS.has(element.localName)) return [];

  const copy = document.createElement(element.localName);

  ATTRIBUTES.forEach((name) => {
    const value = element.getAttribute(name);

    if (value === null || (URL_ATTRIBUTES.includes(name) && !isWebUrl(value))) return;
    copy.setAttribute(name, value);
  });
  if (element.localName === 'a') {
    copy.setAttribute('target', '_blank');
    copy.setAttribute('rel', 'noopener noreferrer');
  }
  copy.append(...[...element.childNodes].flatMap(allowedCopies));

  return [copy];
};

/** The nodes of a credit's HTML, its links opening in a new tab */
const nodesOfCredit = (html: string): Node[] => {
  // The content of a template is parsed without loading its images or running anything
  const template = document.createElement('template');

  template.innerHTML = html;

  return [...template.content.childNodes].flatMap(allowedCopies);
};

/** The nodes of the credits, one after the other. Each is parsed alone: a tag left open in one does not take in the
 * next */
export const nodesOfCredits = (credits: readonly string[]): Node[] =>
  credits.flatMap((credit, i) => [...(i > 0 ? [document.createTextNode(' | ')] : []), ...nodesOfCredit(credit)]);
