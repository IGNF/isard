/**
 * React: a component per declared layer and per map value set while mounted, and the entry `isard/react`.
 * `react/components.api.tsx` holds a feature layer's component (`<Circles data={…} color="…" />` for
 * `<Layer type="circles" …>`), a map layer's (`component = "StreetWind"`: `<Layer type="streetWind">`), a map
 * method's (`component = "ClipVolume"` on `setClipVolume`: the value set while mounted, its props its fields, the
 * event `changed` told back as `onChange`; `collected`: the values of all those mounted given together,
 * `<Viewshed>`), a scene object's (`component = "Effect"`: made anew when what it is created with changes, its settings
 * set), and the handle of each layer type (`LayerHandles`). `react/index.ts`
 * exports them with the hand-written root, context, markers and hooks (`react/index.hand-written.ts`). The settings are
 * `<IsardMap>`'s props already: it takes them again through the options the TypeScript target writes
 * (`map/live-options.ts`)
 */

import { dirname, relative } from 'node:path';
import type { Output, Target } from 'wasm-facade';
import { HEADER, joined, lowerFirst, tsDoc } from '../model.ts';
import { type MapLayer, type MapMethod, type Model, outputsOf, type SceneObject } from '../patterns.ts';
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

    if (component.collected) return collectedComponent(name, method);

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

/** A map method's component whose values are given together (`collected`), those of all the ones mounted */
const collectedComponent = (name: string, method: string): string[] => [
  `export type ${name}Props = ${name}Options;`,
  '',
  `const ${lowerFirst(name)}s: Collection<${name}Options> = {`,
  `  give: (map, values) => map.${method}(values),`,
  '  byMap: new WeakMap(),',
  '};',
  '',
  `/** One value of \`map.${method}\` while mounted; several \`<${name}>\` are given to the map together */`,
  `export const ${name} = (props: ${name}Props): ReactNode => {`,
  `  useCollected(${lowerFirst(name)}s, props);`,
  '',
  '  return null;',
  '};',
  '',
];

/** A scene object's component: added with the map, made anew when an option of its creation changes, each of its
 * settings set as it changes, removed when unmounted */
const sceneObjectComponents = (objects: SceneObject[]): string[] =>
  objects.flatMap(({ component: name, name: type, doc, method, options, creation, settings }) => {
    if (!name) return [];

    const created = creation.map((c) => c.name).join(', ');
    const withDefault = (option: string, value: string | undefined) => (value ? `${option} = ${value}` : option);
    const props = [
      ...creation.map((c) => withDefault(c.name, c.default)),
      // A list left out keeps its identity from render to render
      ...settings.map((s) => withDefault(s.name, s.default === '[]' ? undefined : s.default)),
    ];

    return [
      `/** The props of \`<${name}>\`: the options of \`map.${method}\` */`,
      `export type ${name}Props = ${options.name};`,
      '',
      tsDoc(
        `${firstClause(doc)} (\`map.${method}\`): made anew when what it is created with changes, its settings set`,
      ),
      `export const ${name} = ({ ${props.join(', ')} }: ${name}Props): ReactNode => {`,
      '  const map = useMap();',
      `  const [added, setAdded] = useState<${type}Handle>();`,
      '',
      '  // Added once the map is there, made anew when what it is created with changes, removed when unmounted',
      '  useEffect(() => {',
      '    if (!map) return;',
      '',
      `    const made = map.${method}({ ${created} });`,
      '',
      '    setAdded(made);',
      '',
      '    return () => made.remove();',
      `  }, [map, ${created}]);`,
      ...settings.flatMap((s) => [
        '  useEffect(() => {',
        `    added?.${s.setter}(${s.name}${s.default === '[]' ? ' ?? []' : ''});`,
        `  }, [added, ${s.name}]);`,
      ]),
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
  const values = methods
    .map(({ component }) => [component?.value, `${component?.name}Options`])
    .map(([value, name]) => (value === name ? name : `${value} as ${name}`))
    .sort();
  const objects = model.sceneObjects.filter((o) => o.component);
  const single = methods.some((m) => !m.component?.collected);
  const hooks = [
    ...(methods.some((m) => m.component?.collected) ? ['type Collection', 'useCollected'] : []),
    ...(single || objects.length ? ['useMap'] : []),
    ...(methods.some((m) => m.component?.changed) ? ['useMapEvent'] : []),
    ...(single ? ['useStableOptions'] : []),
  ];
  const fromReact = [
    'type ReactNode',
    ...(single || objects.length ? ['useEffect'] : []),
    ...(objects.length ? ['useState'] : []),
  ];

  return joined([
    `// ${HEADER}`,
    "/** The declared layers and the map's values set while mounted, as components; each layer type's handle */",
    '',
    `import { ${fromReact.join(', ')} } from 'react';`,
    ...modules.map((module) => {
      const names = [...new Set(layers.filter((d) => d.layer.file === module).map((d) => d.layer.name))].sort();

      return `import type { ${names.join(', ')} } from '${fromHere(module)}';`;
    }),
    "import type { FeatureLayerHandles } from '../map/feature-layers.api.ts';",
    "import type { HandWrittenLayerHandles } from '../map/layer-descriptions.hand-written.ts';",
    ...(values.length ? [`import type { ${values.join(', ')} } from '../types.api.ts';`] : []),
    ...objects.map(
      (o) => `import type { ${o.name} as ${o.name}Handle, ${o.options.name} } from '${fromHere(o.file)}';`,
    ),
    ...(hooks.length ? [`import { ${hooks.join(', ')} } from './context.ts';`] : []),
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
    ...sceneObjectComponents(model.sceneObjects),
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
