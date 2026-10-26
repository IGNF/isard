/** Requests that fail as one: an error saying which URL answered which status */

/** A request's failure: `isard: <url>: HTTP <status>` */
export const httpError = (url: string | URL, status: number): Error =>
  new Error(`isard: ${String(url)}: HTTP ${status}`);

/** A response that is ok, else an `httpError` */
export const fetchOk = async (url: string | URL, init?: RequestInit): Promise<Response> => {
  const response = await fetch(url, init);

  if (!response.ok) throw httpError(url, response.status);

  return response;
};
