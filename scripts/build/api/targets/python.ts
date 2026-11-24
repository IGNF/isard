/**
 * Python (`isard-map`): `add_<kind>` per feature layer, its options as typed keywords in snake_case; `set_<setting>`
 * and `get_<setting>` per setting; their docstrings in snake_case (`_map.py`'s regions). An option not given is left
 * out, `None` given is passed on, as `**options` did
 */

import type { Output, Target } from 'wasm-facade';
import { type Api, type Field, pyDoc, pyType, snake, wrap } from '../model.ts';
import { type Model, outputsOf } from '../patterns.ts';

const PATH = 'packages/python/src/isard_map/_map.py';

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
        '        self,',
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
        `    def ${snake(s.setter)}(self, ${name}: ${pyType(api, s.field.type)}) -> None:`,
        ...docstring(s.field.doc, []),
        `        self._call("${s.setter}", ${name})`,
      ];
      const getter = s.getter
        ? [
            '',
            `    def ${snake(s.getter)}(self) -> JsObject:`,
            ...docstring(`${s.field.doc}: the map's, as a handle (\`then=\` gives it as plain data)`, []),
            `        return self._invoke("map", "${s.getter}", (), {})`,
          ]
        : [];

      return [...setter, ...getter].join('\n');
    })
    .join('\n\n');

export const python: Target = {
  name: 'python',
  outputs: outputsOf((model: Model): Output[] => [
    { path: PATH, region: 'features', text: featureLayers(model.api, model) },
    { path: PATH, region: 'settings', text: settings(model.api, model) },
  ]),
};

export default python;
