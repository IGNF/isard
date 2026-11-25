/**
 * React: a component per feature layer, `<Circles data={…} color="…" />` for `<Layer type="circles" …>`, typed by its
 * options (`react/features.api.tsx`). The settings are `<IsardMap>`'s props already: it takes them again through the
 * options the TypeScript target writes (`map/live-options.ts`)
 */

import type { Output, Target } from 'wasm-facade';
import { HEADER, joined, tsDoc } from '../model.ts';
import { type Model, outputsOf } from '../patterns.ts';

/** A layer's component: its class's name, plural (`CircleLayer` → `Circles`) */
export const componentName = (layer: string): string => layer.replace(/Layer$/, 's');

const components = (model: Model): string =>
  joined([
    `// ${HEADER}`,
    '/** The declared feature layers as components: `<Circles data={…} color="…" />` is `<Layer type="circles" …>` */',
    '',
    "import type { ReactNode } from 'react';",
    "import { Layer, type LayerProps } from './Layer.tsx';",
    '',
    ...model.featureLayers.flatMap((layer) => [
      tsDoc(`${layer.options.doc} (\`<Layer type="${layer.kind}">\`)`),
      `export const ${componentName(layer.layer)} = <P = Record<string, unknown>>(`,
      `  props: Omit<LayerProps<P, '${layer.kind}'>, 'type'>,`,
      '): ReactNode => {',
      `  const all: LayerProps<P, '${layer.kind}'> = { ...props, type: '${layer.kind}' };`,
      '',
      `  return <Layer<P, '${layer.kind}'> {...all} />;`,
      '};',
      '',
    ]),
  ]);

export const react: Target = {
  name: 'react',
  outputs: outputsOf((model: Model): Output[] => [
    { path: 'packages/typescript/src/react/features.api.tsx', text: components(model) },
  ]),
};

export default react;
