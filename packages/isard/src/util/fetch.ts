/** Requests that fail as one: an error saying which URL answered which status */

import { requestInit } from './requests.ts';

/** A request's failure: `isard: <url>: HTTP <status>` */
export const httpError = (url: string | URL, status: number): Error =>
  new Error(`isard: ${String(url)}: HTTP ${status}`);

/** A request with the page's rules (`requestInit`: its headers, refused outside the allowed origins: a rejection) */
export const request = async (url: string | URL, init?: RequestInit): Promise<Response> =>
  fetch(url, requestInit(url, init));

/** A request with the page's rules whose response is ok, else an `httpError` */
export const fetchOk = async (url: string | URL, init?: RequestInit): Promise<Response> => {
  const response = await request(url, init);

  if (!response.ok) throw httpError(url, response.status);

  return response;
};
