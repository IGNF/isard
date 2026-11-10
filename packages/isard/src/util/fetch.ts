/** Requests that fail as one: an error saying which URL answered which status */

import { checkUrl, requestInit } from './requests.ts';

/** A request's failure: `isard: <url>: HTTP <status>` */
export const httpError = (url: string | URL, status: number): Error =>
  new Error(`isard: ${String(url)}: HTTP ${status}`);

/** A request with the page's rules (`requestInit`: its headers, refused outside the allowed origins) */
export const request = async (url: string | URL, init?: RequestInit): Promise<Response> =>
  fetch(url, requestInit(url, init));

/** A response that is ok, else an `httpError`; refused outside the allowed origins */
export const fetchOk = async (url: string | URL, init?: RequestInit): Promise<Response> => {
  checkUrl(url);

  const response = await fetch(url, init);

  if (!response.ok) throw httpError(url, response.status);

  return response;
};
