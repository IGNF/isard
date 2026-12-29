/**
 * A worker from another origin than the page's (isard's, from the CDN) is refused: started from a `blob:` script that
 * imports it instead (allowed: the CDN answers with CORS). Its files are then found next to it, on the CDN. Run
 * before isard is imported: by the notebook's widget and by the mobile app's pages (`apps/mobile/scripts/build-examples.ts`)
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
