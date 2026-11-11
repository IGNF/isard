/** NITF images of Briançon (TypeScript, React, web component and React Native): a CADRG-like frame of PLAN IGN, and
 * IGN's ortho in JPEG blocks */

export const FILES = {
  cadrg: 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v11/nitf/briancon-plan.ntf',
  jpeg: 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v11/nitf/briancon-ortho.ntf',
};
export type FileKind = keyof typeof FILES;
export const KINDS: FileKind[] = ['cadrg', 'jpeg'];
export const NAMES: Record<FileKind, string> = { cadrg: 'CADRG frame (VQ)', jpeg: 'JPEG blocks' };
export const IGN = '© IGN';

/** Over Briançon */
export const CAMERA = { center: [6.643, 44.9] as [number, number], zoom: 13.4, pitch: 0, bearing: 0 };
