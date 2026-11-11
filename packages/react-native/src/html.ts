/** The HTML of the page that holds the map: isard from its import map, the page's script, the map's element */
import { ISARD_VERSION, PAGE_SCRIPT } from './page-script.ts';

/** Where the page loads isard from by default: its npm package on jsDelivr, the version this package goes with */
export const DEFAULT_ISARD_URL = `https://cdn.jsdelivr.net/npm/isard@${ISARD_VERSION}/dist/index.js`;

/**
 * A worker from another origin than the page's (isard's, from the CDN) is refused: started from a `blob:` script that
 * imports it instead (allowed: the CDN answers with CORS). Its files are then found next to it, on the CDN. Run
 * before isard is imported
 */
export const WORKER_SHIM = `(() => {
  const Native = window.Worker;
  window.Worker = class extends Native {
    constructor(url, options) {
      const href = new URL(String(url), document.baseURI);
      if (href.origin === location.origin || href.protocol === 'blob:' || href.protocol === 'data:') {
        super(url, options);
        return;
      }
      const source = options && options.type === 'module'
        ? 'import ' + JSON.stringify(href.href) + ';'
        : 'importScripts(' + JSON.stringify(href.href) + ');';
      super(URL.createObjectURL(new Blob([source], { type: 'text/javascript' })), options);
    }
  };
})();`;

/** A script's text kept inside its element: no `</script` closes it early */
export const inScript = (code: string) => code.replace(/<\/script/gi, '<\\/script');

/** milsymbol (MIT), which `isard/military` draws its symbols with, its version the one isard is tested with */
export const MILSYMBOL_URL = 'https://cdn.jsdelivr.net/npm/milsymbol@3.0.5/index.js';

/** isard and its entry points next to it (`isard/geoplateforme`…), and milsymbol, for the page's import map */
const importsOf = (isardUrl: string): Record<string, string> => {
  const dist = isardUrl.slice(0, isardUrl.lastIndexOf('/') + 1);

  return Object.fromEntries([
    ['isard', isardUrl],
    ...['geoplateforme', 'formats', 'projections', 'military'].map((entry) => [`isard/${entry}`, `${dist}${entry}.js`]),
    ['milsymbol', MILSYMBOL_URL],
  ]);
};

/** The page's HTML, isard loaded from `isardUrl` (its `dist/index.js`, the engines and workers next to it) */
export const mapHtml = (isardUrl: string = DEFAULT_ISARD_URL): string => `<!doctype html>
<html>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no">
<style>html, body, #map { margin: 0; width: 100%; height: 100%; overflow: hidden; background: #f2f0eb; }</style>
<script type="importmap">${inScript(JSON.stringify({ imports: importsOf(isardUrl) }))}</script>
<script>${inScript(WORKER_SHIM)}</script>
</head>
<body>
<div id="map"></div>
<script type="module">${inScript(PAGE_SCRIPT)}</script>
</body>
</html>`;
