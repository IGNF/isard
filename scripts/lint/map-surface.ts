/**
 * `map.ts` a thin hand-written shell (decision D2, `.claude/notes/2026-12-23-slice-27-table.md`): what is a
 * declaration (a setting, a camera call, a reading, an event) is declared in Rust and generated into `GeoMapApi`
 * (`map.api.ts`); `GeoMap` keeps only what has no Rust equivalent. A public method of `GeoMap` (neither `private` nor
 * `protected`) outside the list below fails, and so does a name of the list `map.ts` no longer has: the list only
 * shrinks as methods are declared.
 *
 *   bun scripts/lint/map-surface.ts    lists the methods out of place and fails if there is one (`bun run lint`)
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const MAP = join(import.meta.dir, '../../packages/typescript/src/map.ts');

/** `GeoMap`'s public methods written by hand, by why they are */
const HAND_WRITTEN: Record<string, readonly string[]> = {
  // The page's shell: the canvas, its device and engine, the frame loop, XR, the overlays and controls, the end
  shell: [
    'create',
    'getContainer',
    'getCanvas',
    'engine',
    'enterXR',
    'xrSupported',
    'requestRender',
    'frameDue',
    'animate',
    'destroy',
    'addControl',
    'removeControl',
    'attachOverlay',
    'detachOverlay',
    'positionOverlay',
    'getGestures',
    'setGestures',
    'on',
    'emit',
    'track',
    'whenIdle',
  ],
  // The layers' order and the page's objects the map holds (images, glyphs, icons, vector tiles' workers)
  layers: [
    'reorderLayers',
    'detach',
    'hasLayer',
    'keepOnTop',
    'moveLayer',
    'moveLayerToBottom',
    'replaceLayer',
    'placeLayer',
    'glyphs',
    'icons',
    'addImage',
    'hasImage',
    'removeImage',
    'vectorTiles',
    'dropVectorTiles',
    'basemapWorkers',
    'readFeatures',
    'quality',
  ],
  // Still to declare in Rust (27.7c's leftovers): each one leaves this list once generated
  undeclared: [
    'setSwipe',
    'follow',
    'geoidHeight',
    'addEffect',
    'lineOfSight',
    'addLineOfSight',
    'hasRelief',
    'attributions',
    'onAttributionChange',
    'memory',
    'report',
    'stats',
    'setGpuTiming',
    'gpuTimings',
    'pick',
    'pickFeature',
    'projected',
    'metersPerPixel',
    'setBasemap',
    'load',
    'toSpec',
    'setSpec',
    'addGround',
    'addShaderLayer',
    'flowFieldsFromImage',
    'addPhoto',
    'addCrsGrid',
    'addMgrsGrid',
    'gridNorth',
    'addCustomLayer',
    'hover',
  ],
};

/** A member of the class at its indentation: its modifiers and its name, a method or an accessor */
const MEMBER =
  /^ {2}((?:(?:static|async|get|set|private|protected|public|override)\s+)*)(#?[A-Za-z_]\w*)\s*(?:<[^>]*>)?\(/;

const publicMethods = (source: string): string[] => {
  const start = source.indexOf('export class GeoMap ');

  return source
    .slice(start)
    .split('\n')
    .flatMap((line) => {
      const match = MEMBER.exec(line);

      if (!match) return [];

      const [, modifiers = '', name = ''] = match;

      if (/\b(private|protected)\b/.test(modifiers) || name.startsWith('#') || name === 'constructor') return [];

      return [name];
    });
};

const found = new Set(publicMethods(readFileSync(MAP, 'utf8')));
const listed = new Set(Object.values(HAND_WRITTEN).flat());
const outside = [...found].filter((name) => !listed.has(name));
const gone = [...listed].filter((name) => !found.has(name));

if (outside.length > 0 || gone.length > 0) {
  outside.forEach((name) => {
    console.error(`map.ts: GeoMap.${name} is public and not in scripts/lint/map-surface.ts: declare it in Rust`);
  });
  gone.forEach((name) => {
    console.error(`scripts/lint/map-surface.ts: ${name} is no longer a public method of map.ts: take it off the list`);
  });
  process.exit(1);
}
