/** The secrets of the URLs in a text that is shown or logged, left out: a key in a query, a password */

/** The query parameters whose values are shown: those of the OGC services (WMS, WMTS, WFS) and of the tiles. Any other
 * may be a key, whatever its name */
const PUBLIC_PARAMETERS = new Set(
  (
    'service request version layer layers style styles format transparent tilematrixset tilematrix tilerow tilecol ' +
    'bbox crs srs srsname width height typename typenames count startindex outputformat time x y z'
  ).split(' '),
);

/** `text` with the passwords of its URLs dropped, the values of their parameters replaced by `…` but the public ones,
 * and the content of its `data:` URLs dropped. A key written in a URL's path is not told from the path: it stays */
export const withoutSecrets = (text: string): string =>
  text
    .replace(/(data:[\w/+.-]*)[;,]\S*/g, '$1,…')
    .replace(/\/\/[^/\s@?#]*@/g, '//')
    .replace(/([?&#])([^=&#\s]+)=([^&#\s"'<>)]*?)(?=:?(?:[&#\s"'<>)]|$))/g, (all, before: string, name: string) =>
      PUBLIC_PARAMETERS.has(name.toLowerCase()) ? all : `${before}${name}=…`,
    );

/** `error` as it can be shown: itself when its message and its causes' hold no secret, else a copy without them */
export const errorWithoutSecrets = (error: unknown): Error => {
  const given = error instanceof Error ? error : new Error(String(error));
  const message = withoutSecrets(given.message);
  const cause = given.cause instanceof Error ? errorWithoutSecrets(given.cause) : given.cause;

  if (message === given.message && cause === given.cause) return given;

  const shown = new Error(message, cause === undefined ? {} : { cause });

  shown.name = given.name;

  return shown;
};
