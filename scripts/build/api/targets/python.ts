/**
 * Python (`isard-map`): `Map`'s constructor, `GeoMapOptions` as keywords; `add_<kind>` per feature layer, its options
 * as typed keywords in snake_case; the map layers' methods (`add_raster`, `add_tiles3d`), their options as typed
 * keywords too; `set_<setting>` and `get_<setting>` per setting; the map's methods (its camera: `fly_to`,
 * `fit_bounds`…), an options object taken as keywords; their docstrings in snake_case. A whole file, `_map_api.py`:
 * the mixin `MapApi` that `_map.py`'s `Map` inherits. An option not given is left out, `None` given is passed on, as
 * `**options` did
 */

import type { Output, Target } from 'wasm-facade';
import { type Api, type Field, HEADER, pyDoc, pyType, snake, structOf, text, wrap } from '../model.ts';
import { type MapLayer, type MapMethod, type Model, outputsOf } from '../patterns.ts';

const PATH = 'packages/python/src/isard_map/_map_api.py';

/** A keyword's hint: its `py` when it says one */
const keywordType = (api: Api, f: Field): string => text(f.api.py) ?? pyType(api, f.type, text(f.api.ts));

/** A docstring's lines at 8 spaces: its first line, then one line per option */
const docstring = (summary: string, options: Field[]): string[] => {
  const lines = wrap(`"""${pyDoc(summary.split('\n').join(' '))}`, 110, '        ').map((line, i) =>
    i === 0 ? `        ${line}` : line,
  );

  if (options.length === 0) return [`${lines.join('\n')}"""`];

  return [
    ...lines,
    '',
    ...options.flatMap((f) =>
      wrap(`${f.name}: ${pyDoc(f.doc.split('\n').join(' '))}`.trimEnd(), 110, '    ').map((line) => `        ${line}`),
    ),
    '        """',
  ];
};

const featureLayers = (api: Api, model: Model): string =>
  model.featureLayers
    .map((layer) => {
      // A shared style's field the layer declares again (the volumes' `opacity`, of their own default) is its own
      const inherited = (layer.base?.fields ?? []).filter((f) => !layer.own.some((o) => o.name === f.name));
      const fields = [...layer.own, ...inherited, ...layer.creation];

      return [
        `    def add_${snake(layer.kind)}(`,
        '        self: _Map,',
        '        data: Any,',
        '        *,',
        ...fields.map((f) => `        ${f.name}: ${pyType(api, f.type, text(f.api.ts))} | None = UNSET,`),
        '        **more: Any,',
        '    ) -> str:',
        ...docstring(layer.doc, fields),
        `        given = {${fields.map((f) => `"${f.name}": ${f.name}`).join(', ')}}`,
        '        options = {key: value for key, value in given.items() if value is not UNSET}',
        `        return self.add("${layer.kind}", data, **options, **more)`,
      ].join('\n');
    })
    .join('\n\n');

const KEPT = '{key: value for key, value in given.items() if value is not UNSET}';

/** The keywords given, by name */
const givenOf = (fields: Field[]): string =>
  `        given = {${fields.map((f) => `"${f.name}": ${f.name}`).join(', ')}}`;

/**
 * A map's method adding a layer from an options object (`addRaster`, `addSplats`): its options as keywords, or given
 * whole by position (a handle: `m.add_raster(wmts)`); the layer's handle returned
 */
const adding = (api: Api, method: string, doc: string, options: string): string => {
  const fields = fieldsOf(api, options).filter((f) => !f.api.internal);

  return [
    `    def ${snake(method)}(`,
    '        self: _Map,',
    '        options: Any = UNSET,',
    '        *,',
    ...fields.map((f) => `        ${f.name}: ${keywordType(api, f)} | None = UNSET,`),
    '        then: Callable[[Any], None] | None = None,',
    '        **more: Any,',
    '    ) -> JsObject:',
    ...docstring(`${doc}: its handle (\`then=\` gives it as plain data)`, fields),
    givenOf(fields),
    `        keywords = ${KEPT}`,
    '        values = () if options is UNSET else (options,)',
    `        return self._invoke("map", "${method}", values, {**keywords, **more, "then": then})`,
  ].join('\n');
};

/** A map layer added with the map's layers, by its description (`python = "description"`): its required options also
 * by position (`m.add_tiles3d(url)`), its id returned */
const described = (api: Api, layer: MapLayer, type: string): string => {
  const fields = fieldsOf(api, layer.options.name).filter((f) => !f.api.internal);
  // Every field of a flattened struct (a style) may be left out
  const own = new Set((layer.options.fields ?? []).map((f) => f.name));
  const required = fields.filter((f) => own.has(f.name) && !f.type.startsWith('Option<'));
  const optional = fields.filter((f) => !required.includes(f));

  return [
    `    def add_${snake(type)}(`,
    '        self: _Map,',
    ...required.map((f) => `        ${f.name}: ${keywordType(api, f)},`),
    '        *,',
    ...optional.map((f) => `        ${f.name}: ${keywordType(api, f)} | None = UNSET,`),
    '        **more: Any,',
    '    ) -> str:',
    ...docstring(layer.doc, fields),
    givenOf(fields),
    `        options = ${KEPT}`,
    `        return self.add("${type}", **options, **more)`,
  ].join('\n');
};

/** The map layers (not feature layers), and the map's other methods adding them (`addSplats`) */
const mapLayers = (api: Api, model: Model): string =>
  model.mapLayers
    .flatMap((layer) => [
      layer.pythonDescribed && layer.description
        ? described(api, layer, layer.description.type)
        : adding(api, layer.method, layer.doc, layer.options.name),
      ...layer.adds.map((add) => adding(api, add.method, add.doc, add.options.name)),
    ])
    .join('\n\n');

const settings = (api: Api, model: Model): string =>
  model.settings
    .map((s) => {
      const name = s.field.name;
      const setter = [
        `    def ${snake(s.setter)}(self: _Map, ${name}: ${keywordType(api, s.field)}) -> None:`,
        ...docstring(s.field.doc, []),
        `        self._call("${s.setter}", ${name})`,
      ];
      const getter = s.getter
        ? [
            '',
            `    def ${snake(s.getter)}(self: _Map, *, then: Callable[[Any], None] | None = None) -> JsObject:`,
            ...docstring(`${s.field.doc}: the map's, as a handle (\`then=\` gives it as plain data)`, []),
            `        return self._invoke("map", "${s.getter}", (), {"then": then})`,
          ]
        : [];

      return [...setter, ...getter].join('\n');
    })
    .join('\n\n');

/** A struct's fields as Python's keywords, then its flattened structs' */
const fieldsOf = (api: Api, rust: string): Field[] => {
  const fields = structOf(api, rust).fields ?? [];
  // A field named otherwise in the page's object (`name = "loop"`) is that keyword too
  const own = fields
    .filter((f) => !f.api.flatten && f.api.python !== false)
    .map((f) => ({ ...f, name: text(f.api.name) ?? f.name }));

  return [...own, ...fields.filter((f) => f.api.flatten).flatMap((f) => fieldsOf(api, f.type))];
};

/** A `keywords` struct's fields as Python's keywords; none for another type */
const keywordsOf = (api: Api, rust: string): Field[] =>
  api.items.some((item) => item.kind === 'struct' && item.name === rust && item.api.keywords)
    ? fieldsOf(api, rust)
    : [];

/**
 * A map's method: a value that is an options object (a `keywords` struct) taken as its keywords, those of the first
 * value also by position (`m.fly_to((2.35, 48.85), zoom=16, duration=3000)`), those of the others after `*`; the page
 * called with an object of the keywords given per value (one that may be undefined left out when none is given). A
 * method that returns something answers its handle, its values given by position
 */
const mapMethod = (api: Api, method: MapMethod): string => {
  const name = snake(method.name);

  if (method.returns) {
    // A question: its values by position, as the page takes them (`elevation_at((2.35, 48.85))`)
    const left = (p: MapMethod['params'][number]): string => {
      if (p.default) return ` = ${p.default}`;

      return p.optional ? ' = None' : '';
    };
    const params = method.params.map((p) => `, ${snake(p.name)}: ${p.py ?? 'Any'}${left(p)}`).join('');
    const values = method.params.map((p) => `${snake(p.name)},`).join(' ');

    return [
      `    def ${name}(self: _Map${params}, *, then: Callable[[Any], None] | None = None) -> JsObject:`,
      ...docstring(`${method.doc}: as a handle (\`then=\` gives it as plain data)`, []),
      `        return self._invoke("map", "${method.name}", (${values}), {"then": then})`,
    ].join('\n');
  }

  const values = method.params.map((p) => ({ ...p, keywords: keywordsOf(api, p.rust) }));
  const signature = values.flatMap((v, i) => {
    if (v.keywords.length === 0) return [`        ${snake(v.name)}: Any${v.optional ? ' = None' : ''},`];

    const keywords = v.keywords.map((f) => `        ${f.name}: ${keywordType(api, f)} | None = UNSET,`);
    const starred = values.slice(1, i).some((before) => before.keywords.length > 0);

    return i === 0 || starred ? keywords : ['        *,', ...keywords];
  });
  const args = values.map((v) => {
    if (v.keywords.length === 0) return snake(v.name);

    const given = `_given({${v.keywords.map((f) => `"${f.name}": ${f.name}`).join(', ')}})`;

    return v.type.includes('undefined') ? `${given} or None` : given;
  });

  return [
    `    def ${name}(`,
    '        self: _Map,',
    ...signature,
    '    ) -> None:',
    ...docstring(
      method.doc,
      values.flatMap((v) => v.keywords),
    ),
    `        self._call("${method.name}", ${args.join(', ')})`,
  ].join('\n');
};

const mapMethods = (api: Api, model: Model): string =>
  model.mapMethods
    // A method over a function of the SDK (an archive added) stays the page's: its result is a layer object; so does
    // one taking a layer object (`python = false`: a WFS followed into a layer)
    .filter((method) => method.on !== 'function' && method.python)
    .map((method) => mapMethod(api, method))
    .join('\n\n');

/**
 * The widget's constructor: `GeoMapOptions` as keyword-only parameters, as `GeoMap.create` takes them (its camera,
 * the settings and the options of the settings' methods, `terrain`, `sun`…, then what is set at creation only); a
 * camera field's `py_default` is the widget's start view. The widget's own `height` after them, then `more` (an
 * option in camelCase). The widget is made (`super().__init__`), then `Map._start` given the options passed on
 */
const widgetConstructor = (api: Api, model: Model): string => {
  const options = structOf(api, 'GeoMapOptions');
  const camera = (options.fields ?? []).find((f) => f.name === 'camera');
  const startView = camera ? fieldsOf(api, camera.type) : [];
  // A setting's method taken as an option (`setTerrain`'s `terrain`): its value as a field
  const optionFields = model.mapMethods.flatMap((m): Field[] =>
    m.option && m.params[0]
      ? [{ name: snake(m.option), doc: m.doc, type: m.params[0].rust, api: { py: m.params[0].py } }]
      : [],
  );
  const settings = [...model.settings.map((s) => s.field), ...optionFields];
  // What is set at creation only: its own fields, not the camera and the settings it flattens
  const created = (options.fields ?? []).filter((f) => !f.api.flatten && f.api.python !== false);
  const fields = [...startView, ...settings, ...created];
  const keyword = (f: Field): string => {
    const start = text(f.api.py_default);
    const hint = keywordType(api, f);

    if (start) return `        ${f.name}: ${hint} = ${start},`;

    // `None` given is passed on (then left out): a hint without it says it, but for any
    const given = hint === 'Any' || hint.endsWith('| None') ? hint : `${hint} | None`;

    return `        ${f.name}: ${given} = UNSET,`;
  };

  return [
    '    def __init__(',
    '        self,',
    '        *,',
    ...fields.map(keyword),
    '        height: str = "500px",',
    '        **more: Any,',
    '    ) -> None:',
    ...docstring(
      "The map made with the options of `GeoMap.create` (its camera, its settings, what is set at creation only), all of France when no camera is given; `height`: the map's in the notebook (CSS); `more`: another option, in snake_case or camelCase",
      fields,
    ),
    '        super().__init__(height=height)',
    givenOf(fields),
    `        self._start({**${KEPT}, **more})`,
  ].join('\n');
};

/** The mixin: the methods of both patterns, over what `Map` gives them (`add`, `_call`, `_invoke`) */
const file = (api: Api, model: Model): string => {
  const methods = [
    widgetConstructor(api, model),
    featureLayers(api, model),
    mapLayers(api, model),
    settings(api, model),
    mapMethods(api, model),
  ].join('\n\n');
  const typing = ['Any', ...(methods.includes('Literal[') ? ['Literal'] : []), 'Protocol'];

  return [
    `# ${HEADER}`,
    `"""The map's methods made from the Rust declarations: the feature and map layers it adds, its settings' setters and`,
    'getters, its camera\'s methods (`Map` inherits them)"""',
    '',
    'from __future__ import annotations',
    '',
    'from collections.abc import Callable, Sequence',
    `from typing import ${typing.join(', ')}`,
    '',
    'from ._data import camel',
    'from ._js import JsObject',
    '',
    '',
    'class _Unset:',
    '    """An option not given, left out of the options (`None` given is passed on)"""',
    '',
    '    def __repr__(self) -> str:',
    '        return "unset"',
    '',
    '',
    'UNSET: Any = _Unset()',
    '',
    '',
    'def _given(keywords: dict[str, Any]) -> dict[str, Any]:',
    '    """The keywords given (not `UNSET`) as the page reads an options object: in camelCase, a tuple as a list"""',
    '    return {camel(k): list(v) if isinstance(v, tuple) else v for k, v in keywords.items() if v is not UNSET}',
    '',
    '',
    'class _Map(Protocol):',
    '    """What `Map` gives the methods below"""',
    '',
    '    def add(self, type: str, data: Any = None, id: str | None = None, **settings: Any) -> Any: ...',
    '',
    '    def _call(self, method: str, *args: Any) -> None: ...',
    '',
    '    def _invoke(self, target: str, method: str, args: Sequence[Any], kwargs: dict[str, Any]) -> JsObject: ...',
    '',
    '',
    'class MapApi:',
    `    """The feature and map layers', the settings' and the camera's methods of \`Map\`"""`,
    '',
    methods,
    '',
  ].join('\n');
};

export const python: Target = {
  name: 'python',
  outputs: outputsOf((model: Model): Output[] => [{ path: PATH, text: file(model.api, model) }]),
};

export default python;
