/**
 * Python (`isard-map`): `add_<kind>` per feature layer, its options as typed keywords in snake_case; `set_<setting>`
 * and `get_<setting>` per setting; their docstrings in snake_case. A whole file, `_map_api.py`: the mixin `MapApi` that
 * `_map.py`'s `Map` inherits. An option not given is left out, `None` given is passed on, as `**options` did
 */

import type { Output, Target } from 'wasm-facade';
import { type Api, type Field, HEADER, pyDoc, pyType, snake, wrap } from '../model.ts';
import { type Model, outputsOf } from '../patterns.ts';

const PATH = 'packages/python/src/isard_map/_map_api.py';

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
      wrap(`${f.name}: ${pyDoc(f.doc.split('\n').join(' '))}`, 110, '    ').map((line) => `        ${line}`),
    ),
    '        """',
  ];
};

const featureLayers = (api: Api, model: Model): string =>
  model.featureLayers
    .map((layer) => {
      const fields = [...layer.own, ...(layer.base?.fields ?? []), ...layer.creation];

      return [
        `    def add_${snake(layer.kind)}(`,
        '        self: _Map,',
        '        data: Any,',
        '        *,',
        ...fields.map((f) => `        ${f.name}: ${pyType(api, f.type)} | None = UNSET,`),
        '        **more: Any,',
        '    ) -> str:',
        ...docstring(layer.options.doc, fields),
        `        given = {${fields.map((f) => `"${f.name}": ${f.name}`).join(', ')}}`,
        '        options = {key: value for key, value in given.items() if value is not UNSET}',
        `        return self.add("${layer.kind}", data, **options, **more)`,
      ].join('\n');
    })
    .join('\n\n');

const settings = (api: Api, model: Model): string =>
  model.settings
    .map((s) => {
      const name = s.field.name;
      const setter = [
        `    def ${snake(s.setter)}(self: _Map, ${name}: ${pyType(api, s.field.type)}) -> None:`,
        ...docstring(s.field.doc, []),
        `        self._call("${s.setter}", ${name})`,
      ];
      const getter = s.getter
        ? [
            '',
            `    def ${snake(s.getter)}(self: _Map) -> JsObject:`,
            ...docstring(`${s.field.doc}: the map's, as a handle (\`then=\` gives it as plain data)`, []),
            `        return self._invoke("map", "${s.getter}", (), {})`,
          ]
        : [];

      return [...setter, ...getter].join('\n');
    })
    .join('\n\n');

/** The mixin: the methods of both patterns, over what `Map` gives them (`add`, `_call`, `_invoke`) */
const file = (api: Api, model: Model): string => {
  const methods = [featureLayers(api, model), settings(api, model)].join('\n\n');
  const typing = ['Any', ...(methods.includes('Literal[') ? ['Literal'] : []), 'Protocol'];

  return [
    `# ${HEADER}`,
    `"""The map's methods made from the Rust declarations: the feature layers it adds, its settings' setters and getters`,
    '(`Map` inherits them)"""',
    '',
    'from __future__ import annotations',
    '',
    'from collections.abc import Sequence',
    `from typing import ${typing.join(', ')}`,
    '',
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
    `    """The feature layers' and the settings' methods of \`Map\`"""`,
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
