import { join, normalize } from 'node:path';
import puppeteer from 'puppeteer-core';
const root = join(import.meta.dir, '..');
const server = Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(request) {
  const path = normalize(new URL(request.url).pathname).replace(/^(\.\.[/\\])+/, '');
  const file = Bun.file(join(root, path.endsWith('/') ? `${path}index.html` : path));
  return (await file.exists()) ? new Response(file) : new Response('Not found', { status: 404 }); } });
const browser = await puppeteer.launch({ executablePath: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', headless: false, args: ['--no-sandbox'] });
const page = await browser.newPage();
await page.setViewport({ width: 1024, height: 640 });
page.on('console', (m) => { if (m.type() === 'error' && !m.text().includes('404')) console.log('console', m.text().slice(0, 300)); });
await page.evaluateOnNewDocument('window.__isardProfile = true');
if (process.env.FALLBACK) await page.evaluateOnNewDocument(() => Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined }));
await page.goto(`http://127.0.0.1:${server.port}/examples/pointcloud/`);
await new Promise((r) => setTimeout(r, 20000));
console.log(await page.evaluate(`(async () => { const map = window.__isardMaps[0]; const out = []; for (const p of [[512, 320], [400, 400], [650, 250]]) { const f = await map.pickFeature(p); out.push(f ? JSON.stringify(f.feature).slice(0, 220) : null); } return out.join('\\n'); })()`));
await browser.close(); server.stop(true);
