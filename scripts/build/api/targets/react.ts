/**
 * React: a component per declared layer and per map value set while mounted, and the entry `isard/react`.
 * `react/components.api.tsx` holds a feature layer's component (`<Circles data={…} color="…" />` for
 * `<Layer type="circles" …>`), a map layer's (`component = "StreetWind"`: `<Layer type="streetWind">`), a map
 * method's (`component = "ClipVolume"` on `setClipVolume`: the value set while mounted, its props its fields, the
 * event `changed` told back as `onChange`), and the handle of each layer type (`LayerHandles`). `react/index.ts`
 * exports them with the hand-written root, context, markers and hooks (`react/index.hand-written.ts`). The settings are
 * `<IsardMap>`'s props already: it takes them again through the options the TypeScript target writes
 * (`map/live-options.ts`)
 */

import { dirname, relative } from 'node:path';
import type { Output, Target } from 'wasm-facade';
import { HEADER, joined, tsDoc } from '../model.ts';
import { type MapLayer, type MapMethod, type Model, outputsOf } from '../patterns.ts';
import { exportsOf, publicNames } from './index.ts';

const T = 'packages/typescript/src';
const COMPONENTS = `${T}/react/components.api.tsx`;

/** A layer's component: its class's name, plural (`CircleLayer` → `Circles`) */
export const componentName = (layer: string): string => layer.replace(/Layer$/, 's');

/** A module of the sources as the components' file imports it */
const fromHere = (module: string): string => {
  const path = relative(dirname(COMPONENTS), `${T}/${module}`);

  return path.startsWith('.') ? path : `./${path}`;
};

/** The map layers by their type in a map's description, with the class each type gives */
const described = (mapLayers: MapLayer[]): { type: string; layer: MapLayer }[] =>
  mapLayers.flatMap((layer) => [
    ...(layer.description ? [{ type: layer.description.type, layer }] : []),
    ...layer.adds.flatMap((add) => (add.description ? [{ type: add.description, layer }] : [])),
  ]);

const featureComponents = (model: Model): string[] =>
  model.featureLayers.flatMap((layer) => [
    tsDoc(`${layer.doc} (\`<Layer type="${layer.kind}">\`)`),
    `export const ${componentName(layer.layer)} = <P = Record<string, unknown>>(`,
    `  props: Omit<LayerProps<P, '${layer.kind}'>, 'type'>,`,
    '): ReactNode => {',
    `  const all: LayerProps<P, '${layer.kind}'> = { ...props, type: '${layer.kind}' };`,
    '',
    `  return <Layer<P, '${layer.kind}'> {...all} />;`,
    '};',
    '',
  ]);

/** A documentation's first clause, up to its first colon or full stop */
const firstClause = (doc: string): string => doc.replace(/\s+/g, ' ').split(/[:.](?:\s|$)/)[0] ?? doc;

const mapLayerComponents = (mapLayers: MapLayer[]): string[] =>
  mapLayers.flatMap((layer) => {
    const name = layer.component;
    const type = layer.description?.type;

    if (!name) return [];
    if (!type) throw new Error(`api: ${layer.name}'s component needs its type in a map's description`);

    return [
      `/** The props of \`<${name}>\`: the options of \`map.${layer.method}\` */`,
      `export type ${name}Props = Omit<LayerProps<Record<string, unknown>, '${type}'>, 'type'>;`,
      '',
      tsDoc(`${firstClause(layer.doc)} (\`map.${layer.method}\`: its options as props)`),
      `export const ${name} = (props: ${name}Props): ReactNode => <Layer type="${type}" {...props} />;`,
      '',
    ];
  });

/** A map method's component: its value set while mounted, set again when its props change (compared by value, the
 * functions by identity), undefined once unmounted; the map's own change of it told back */
const methodComponents = (methods: MapMethod[]): string[] =>
  methods.flatMap(({ name: method, params, component }) => {
    if (!component) return [];

    const { name, changed } = component;
    const value = params[0]?.name ?? 'value';
    const options = `${name}Options`;
    const props = changed ? `{ onChange, ...${value} }` : value;

    return [
      ...(changed
        ? [
            `export type ${name}Props = ${options} & {`,
            `  /** Changed by the map itself (\`'${changed}'\`): keep it in a state to follow it */`,
            `  onChange?: (${value}: ${options}) => void;`,
            '};',
          ]
        : [`export type ${name}Props = ${options};`]),
      '',
      `/** \`map.${method}\` while mounted: set again when its props change (compared by value), taken off when unmounted */`,
      `export const ${name} = (${props}: ${name}Props): ReactNode => {`,
      '  const map = useMap();',
      `  const stable = useStableOptions(${value});`,
      '',
      '  // Taken off when unmounted',
      '  useEffect(() => {',
      '    if (!map) return;',
      '',
      `    return () => map.${method}(undefined);`,
      '  }, [map]);',
      '  // Set again when its props change',
      '  useEffect(() => {',
      `    map?.${method}(stable);`,
      '  }, [map, stable]);',
      ...(changed ? [`  useMapEvent('${changed}', (moved) => onChange?.(moved));`] : []),
      '',
      '  return null;',
      '};',
      '',
    ];
  });

const components = (model: Model): string => {
  const layers = described(model.mapLayers);
  const modules = [...new Set(layers.map((d) => d.layer.file))].sort();
  const methods = model.mapMethods.filter((m) => m.component);
  const values = methods.map((m) => `${m.component?.value} as ${m.component?.name}Options`).sort();
  const events = methods.some((m) => m.component?.changed);

  return joined([
    `// ${HEADER}`,
    "/** The declared layers and the map's values set while mounted, as components; each layer type's handle */",
    '',
    `import { type ReactNode${methods.length ? ', useEffect' : ''} } from 'react';`,
    ...modules.map((module) => {
      const names = [...new Set(layers.filter((d) => d.layer.file === module).map((d) => d.layer.name))].sort();

      return `import type { ${names.join(', ')} } from '${fromHere(module)}';`;
    }),
    "import type { FeatureLayerHandles } from '../map/feature-layers.api.ts';",
    "import type { HandWrittenLayerHandles } from '../map/layer-descriptions.hand-written.ts';",
    ...(values.length ? [`import type { ${values.join(', ')} } from '../types.api.ts';`] : []),
    ...(methods.length
      ? [`import { useMap, ${events ? 'useMapEvent, ' : ''}useStableOptions } from './context.ts';`]
      : []),
    "import { Layer, type LayerProps } from './Layer.tsx';",
    '',
    '/** The handle of a layer by its type */',
    'export interface LayerHandles<P = Record<string, unknown>> extends FeatureLayerHandles<P>, HandWrittenLayerHandles {',
    ...layers.map((d) => `  ${d.type}: ${d.layer.name};`),
    '}',
    '',
    ...featureComponents(model),
    ...mapLayerComponents(model.mapLayers),
    ...methodComponents(model.mapMethods),
  ]);
};

/** `isard/react`'s documentation, shown by the editors and at the top of its declarations */
const ABOUT = [
  '/**',
  ' * Isard in React: the map, its layers, markers, popups, panels and effects as components, created when they mount,',
  ' * updated by the least their props need and removed when they unmount.',
  ' *',
  ' * ```tsx',
  ' * <IsardMap preset="ign-3d" center={[2.35, 48.85]} zoom={15} style={{ height: 400 }}>',
  ' *   <VectorTiles style={OPENFREEMAP_STYLES.liberty}>',
  ' *     <Geometry roofs="generated" />',
  ' *     <Trees />',
  ' *     <Labels />',
  ' *   </VectorTiles>',
  ' *   <Layer type="lines" data={routes} color="#0057b8" width={3} />',
  ' *   <Marker lonLat={[2.35, 48.85]}><Popup>Here</Popup></Marker>',
  ' * </IsardMap>',
  ' * ```',
  ' */',
];

const entry = (text: string): string =>
  joined([
    `// ${HEADER}`,
    ...ABOUT,
    '',
    ...exportsOf('components.api.tsx', publicNames(text)),
    "export * from './index.hand-written.ts';",
  ]);

export const react: Target = {
  name: 'react',
  outputs: outputsOf((model: Model): Output[] => {
    const text = components(model);

    return [
      { path: COMPONENTS, text },
      { path: `${T}/react/index.ts`, text: entry(text) },
    ];
  }),
};

export default react;
