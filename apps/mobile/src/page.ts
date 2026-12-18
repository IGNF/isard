/**
 * An example's page in the app's WebView: its markup and styles, isard imported from jsDelivr (the version the
 * examples were bundled for; its workers started through `WORKER_SHIM`), then its code. A data file it reads (the
 * wind's GRIB2, the mall's GeoJSON) is asked of the app by name before its code runs, and found by
 * `__isardFile(name)`: a `blob:` URL of its bytes, which its workers can fetch too
 */
import { ISARD_VERSION, PAGES } from './generated/examples';

/** Where the page loads isard from: its package on jsDelivr, and its entry points by name */
const ISARD_DIST = `https://cdn.jsdelivr.net/npm/isard@${ISARD_VERSION}/dist`;
export const ISARD_URL = `${ISARD_DIST}/index.js`;
const IMPORTS = {
  isard: ISARD_URL,
  'isard/formats': `${ISARD_DIST}/formats.js`,
  'isard/projections': `${ISARD_DIST}/projections.js`,
  'isard/geoplateforme': `${ISARD_DIST}/geoplateforme.js`,
};

/**
 * A worker from another origin than the page's (isard's, from the CDN) is refused: started from a `blob:` script that
 * imports it instead (allowed: the CDN answers with CORS). Its files are then found next to it, on the CDN. Run
 * before isard is imported
 */
const WORKER_SHIM = `(() => {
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
const inScript = (code: string) => code.replace(/<\/script/gi, '<\\/script');

/** A phone's map options (`GeoMapOptions`) when an example sets none: iOS closes a page past some gigabyte. The medium
 * quality draws a phone's three pixels per point as one and a half, and stops a tilted city's vector tiles before the
 * horizon (Paris tilted 65°: 715 MB of a page against 950); tilted no more than 65°, as the horizon's tiles weigh
 * most (Paris by night at 70°: some 130 MB of a page more than at 65°) */
const PHONE_OPTIONS = { quality: 'medium', maxPitch: 65 } as const;

/** The options of a page iOS closed once (its memory), loaded again: the low quality, tilted no more than 60° */
export const LIGHT_OPTIONS = { quality: 'low', maxPitch: 60 } as const;

/** The options a phone's page gives the maps it makes */
type PhoneOptions = typeof PHONE_OPTIONS | typeof LIGHT_OPTIONS;

/** The page's origin: isard's files beside its own, the examples' services answering it */
export const PAGE_BASE = 'https://cdn.jsdelivr.net/';

/** The data files asked of the app, and what the page does with each one sent back (`__isardReceive`); its errors
 * told to the app */
const FILES_SCRIPT = `(() => {
  const urls = {};
  const waiting = {};
  const post = (message) => window.ReactNativeWebView && window.ReactNativeWebView.postMessage(JSON.stringify(message));
  window.__isardFile = (name) => urls[name];
  window.__isardAsk = (name) => new Promise((resolve, reject) => {
    waiting[name] = { resolve, reject };
    post({ type: 'file', name });
  });
  window.__isardReceive = async (name, base64, error) => {
    const asked = waiting[name];
    if (!asked) return;
    if (error) return asked.reject(new Error(error));
    const blob = await (await fetch('data:application/octet-stream;base64,' + base64)).blob();
    urls[name] = URL.createObjectURL(blob);
    asked.resolve();
  };
  window.__isardWarn = (message) => post({ type: 'error', message });
  window.addEventListener('error', (e) => post({ type: 'error', message: String(e.message) }));
  window.addEventListener('unhandledrejection', (e) => post({ type: 'error', message: String(e.reason && e.reason.message || e.reason) }));
})();`;

/**
 * The app's look over the example's own styles: the panel as a sheet of frosted glass along the bottom, clear of the
 * home indicator; buttons as pills; the map's controls, popups and credits rounded and translucent; room at the top for
 * the app's back button
 */
const APP_STYLE = `
html body { font-family: -apple-system, system-ui, 'Segoe UI', sans-serif; -webkit-font-smoothing: antialiased; }
html body .panel {
  left: 10px; right: 10px; bottom: calc(10px + env(safe-area-inset-bottom)); top: auto; max-width: none;
  max-height: 46vh; overflow-y: auto; padding: 14px 16px 16px; border-radius: 22px;
  background: rgb(255 255 255 / 0.78); backdrop-filter: saturate(1.8) blur(22px); -webkit-backdrop-filter: saturate(1.8) blur(22px);
  box-shadow: 0 10px 40px rgb(16 24 40 / 0.22), inset 0 0 0 0.5px rgb(255 255 255 / 0.6);
  color: #101828; font-size: 14px; line-height: 1.45;
}
html body .panel h1 { font-size: 17px; font-weight: 700; letter-spacing: -0.01em; margin: 0 0 6px; }
html body .panel.folded { padding: 12px 16px; }
html body .panel.folded h1 { margin: 0; }
html body .panel h1::after, html body .panel.folded h1::after { content: ''; float: right; width: 34px; height: 5px; margin-top: 8px; border-radius: 3px; background: rgb(16 24 40 / 0.18); }
html body .panel button, html body .panel select {
  font: 600 14px -apple-system, system-ui, sans-serif; color: #101828; padding: 8px 14px; border-radius: 999px;
  border: 0; background: rgb(16 24 40 / 0.07); margin: 2px 2px 2px 0;
}
html body .panel button.on, html body .panel button[aria-pressed='true'] { background: #2f6fd1; color: #fff; }
html body .panel input[type='range'] { width: 100%; accent-color: #2f6fd1; }
html body .isard-ctrl-group { border-radius: 14px; overflow: hidden; box-shadow: 0 4px 16px rgb(16 24 40 / 0.18); }
html body .isard-ctrl-group button { width: 40px; height: 40px; background: rgb(255 255 255 / 0.85); backdrop-filter: blur(16px); }
html body .isard-popup-content { border-radius: 16px; box-shadow: 0 10px 30px rgb(16 24 40 / 0.25); padding: 12px 14px; }
html body .isard-attrib { border-radius: 10px 0 0 0; font-size: 10px; opacity: 0.8; }
html body .isard-ctrl-search, html body .isard-ctrl-minimap { margin-top: calc(56px + env(safe-area-inset-top)); }
`;

/** On a phone the panel starts folded, the map first: its title unfolds it (\`shared/page.ts\`) */
const FOLD_SCRIPT = `document.querySelectorAll('.panel').forEach((panel) => panel.classList.add('folded'));`;

/** The page of an example by its slug, its maps made with `phone` unless it says otherwise */
export const exampleHtml = (slug: string, phone: PhoneOptions = PHONE_OPTIONS): string => {
  const page = PAGES[slug];

  if (!page) return '<!doctype html><p>Unknown example</p>';

  // Its data files first, its maps made with a phone's options unless it says otherwise, then its code as a module
  // (a blob: isard from the import map)
  const start = `
await Promise.all(${JSON.stringify(page.files)}.map((name) => window.__isardAsk(name)));
const { GeoMap } = await import('isard');
const create = GeoMap.create;
GeoMap.create = async (container, options = {}) => {
  const map = await create.call(GeoMap, container, { ...${JSON.stringify(phone)}, ...options });
  // The GPU device lost, the map made again lighter or left blank: told to the app (an isard without the event says
  // nothing)
  try {
    map.on('gpulost', ({ reason, message, losses, restored }) =>
      window.__isardWarn(\`the GPU device was lost (\${reason}: \${message}; \${losses} so far), \${restored === false ? 'no new device: the map left blank' : 'the map made again, lighter'}\`));
  } catch {}
  return map;
};
await import(URL.createObjectURL(new Blob([${JSON.stringify(page.script)}], { type: 'text/javascript' })));`;

  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover">
<style>${page.style}</style>
<style>${APP_STYLE}</style>
<script type="importmap">${inScript(JSON.stringify({ imports: IMPORTS }))}</script>
<script>${inScript(WORKER_SHIM)}</script>
<script>${inScript(FILES_SCRIPT)}</script>
</head>
<body>
${page.body}
<script>${inScript(FOLD_SCRIPT)}</script>
<script type="module">${inScript(start)}</script>
</body>
</html>`;
};
