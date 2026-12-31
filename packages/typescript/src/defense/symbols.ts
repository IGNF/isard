/**
 * The military symbols' images (`addMilitarySymbols`, `generated/defense/symbols.ts`), the page's side: the
 * application's provider called for the images the layer misses, each handed to the map's images, and removed from
 * them once no symbol has it. Which images are missing or no longer used, their names, the size asked and each
 * feature's icon are the defense module's (`isard-layers::defense::symbol_images`).
 */

import { type FeatureData, featuresOf } from '../data/features.ts';
import type { MilitarySymbolOptions } from '../generated/defense/symbols.ts';
import { MilitarySymbolImages } from '../generated/wasm/isard_defense.js';
import type { GeoMap } from '../map.ts';
import { listOf, styleValues } from '../style/values.ts';
import { defenseModule } from './module.ts';

/** A feature's icon in the symbols' layer: its image among the map's (empty: none), its offset in CSS pixels */
export interface MilitaryIcon {
  image: string;
  offset: [number, number];
}

/** What the module asks the provider (`Request` in Rust): a symbol, and the name its image takes */
interface MilitarySymbolRequest {
  key: string;
  sidc: string;
  size: number;
  /** The symbol's fields, as JSON text */
  fields: string;
  pixelRatio: number;
}

/** The icons of a layer of military symbols: `of(data)` asks the provider for the images not asked yet, adds them to
 * the map's and gives each feature's icon, the images no feature has any more removed; `release()` once the layer is
 * removed */
export const militaryIcons = <P>(
  map: Pick<GeoMap, 'addImage' | 'removeImage'>,
  options: MilitarySymbolOptions<P>,
): { of(data: FeatureData<P>): MilitaryIcon[]; release(): void } => {
  defenseModule();

  const images = new MilitarySymbolImages();
  let released = false;
  const remove = (names: string[]) => {
    names.forEach((name) => {
      map.removeImage(name);
    });
  };

  return {
    of: (data) => {
      const features = featuresOf(data);
      const values = styleValues({ sidc: options.sidc }, listOf(features));
      const symbols = JSON.stringify(
        features.map((f, i) => ({
          // An expression may give no value (a property the feature does not have), or a number
          sidc: String(values.of(options.sidc, i) ?? ''),
          fields: JSON.stringify(options.symbol?.(f.properties, i) ?? {}),
        })),
      );
      const missing: MilitarySymbolRequest[] = JSON.parse(images.missing(symbols, options.size));

      missing.forEach(({ key, sidc, size, fields, pixelRatio }) => {
        const image = options.provider(sidc, size, JSON.parse(fields));

        if (!image) {
          images.absent(key);

          return;
        }
        map.addImage(key, { width: image.width, height: image.height, data: image.rgba }, { pixelRatio });
        images.keep(key, image.width, image.height, image.anchorX, image.anchorY);
      });

      const icons: MilitaryIcon[] = JSON.parse(images.icons(symbols, options.size));

      // Once the layer has its new data: an image removed that its icons still name would have it labelled twice
      queueMicrotask(() => {
        if (!released) remove(images.forgetUnused());
      });

      return icons;
    },
    release: () => {
      released = true;
      remove(images.forgetAll());
      images.free();
    },
  };
};
