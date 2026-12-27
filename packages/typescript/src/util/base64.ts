/** Bytes from base64 (the embedded modules' bytes): natively where there is `Uint8Array.fromBase64` (Chromium 140,
 * Firefox 133, Safari 18.2), else from `atob`'s string */

const native: unknown = Reflect.get(Uint8Array, 'fromBase64');

export const bytesOfBase64 = (base64: string): Uint8Array<ArrayBuffer> => {
  const decoded: unknown = typeof native === 'function' ? native.call(Uint8Array, base64) : undefined;

  if (decoded instanceof Uint8Array && decoded.buffer instanceof ArrayBuffer) return new Uint8Array(decoded.buffer);

  const text = atob(base64);
  const bytes = new Uint8Array(text.length);

  for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);

  return bytes;
};

/**
 * What makes the embedded module `name` ready, once: compiled from the package's bytes (`embedded`) at the first call
 * that needs it, so that these stay synchronous, on the page (a worker's bundle holds no bytes); `started` then runs
 */
export const embeddedModule = (
  name: string,
  embedded: string | undefined,
  start: (from: { module: WebAssembly.Module }) => unknown,
  started: () => void = () => undefined,
): (() => void) => {
  let ready = false;

  return () => {
    if (ready) return;
    if (embedded === undefined) throw new Error(`isard: the ${name} module is the page's, not a worker's`);
    start({ module: new WebAssembly.Module(bytesOfBase64(embedded)) });
    ready = true;
    started();
  };
};
