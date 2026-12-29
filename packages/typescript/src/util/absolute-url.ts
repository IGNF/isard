/** The page's relative URLs made absolute: the workers and the engine would resolve them against their own address */

import { isRecord } from './guards.ts';

/** What relative URLs resolve against, as `fetch` resolves them: the page's base (its `<base>`), a worker's own address;
 * undefined out of a browser */
export const baseUrl = (): string | undefined => {
  const page: unknown = Reflect.get(globalThis, 'document');
  const at: unknown = Reflect.get(globalThis, 'location');

  if (isRecord(page) && typeof page.baseURI === 'string') return page.baseURI;

  return isRecord(at) && typeof at.href === 'string' ? at.href : undefined;
};

/** A URL made absolute (relative to `base`, the page's by default); as it is when it cannot be */
export const absoluteUrl = (url: string | URL, base = baseUrl()): string =>
  base !== undefined && URL.canParse(String(url), base) ? new URL(url, base).href : String(url);
