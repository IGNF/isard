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
