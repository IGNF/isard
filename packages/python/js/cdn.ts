/** What the widget takes from jsDelivr beside isard: how its workers start from there, and milsymbol */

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

/** milsymbol (MIT), which `isard/military` draws its symbols with, its version the one isard is tested with */
export const MILSYMBOL_URL = 'https://cdn.jsdelivr.net/npm/milsymbol@3.0.5/index.js';
