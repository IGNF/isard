/**
 * The sandbox's Python: Pyodide (CPython in WebAssembly, loaded from jsDelivr at a fixed version when a Python example
 * opens), isard-map's modules written into it (docs/public/sandbox/python.json), and `anywidget` played by a small
 * module that hands the widget's messages and traits to the page (`isard_sandbox`). The example's script runs as in a
 * notebook: its map's state is drawn by the widget's own script in the run's page, the clicks and answers of that page
 * go back to its Python
 */

/** Pyodide's version, fixed */
const VERSION = '0.27.2';
const BASE = `https://cdn.jsdelivr.net/pyodide/v${VERSION}/full/`;

/** The part of Pyodide the sandbox uses: a Python object in JavaScript, a callable called as a function */
interface Proxy {
  destroy(): void;
}

interface Pyodide {
  FS: { mkdirTree(path: string): void; writeFile(path: string, text: string): void };
  registerJsModule(name: string, module: Record<string, unknown>): void;
  runPythonAsync(code: string, options?: { globals?: unknown }): Promise<unknown>;
  loadPackage(names: string | string[]): Promise<void>;
  loadPackagesFromImports(code: string): Promise<void>;
  setStdout(options: { batched: (text: string) => void }): void;
  setStderr(options: { batched: (text: string) => void }): void;
  globals: { get(name: string): unknown };
}

const isPyodide = (value: unknown): value is Pyodide =>
  typeof value === 'object' && value !== null && typeof Reflect.get(value, 'runPythonAsync') === 'function';

const isProxy = (value: unknown): value is Proxy =>
  (typeof value === 'function' || (typeof value === 'object' && value !== null)) && 'destroy' in value;

const isCallable = (value: unknown): value is Proxy & ((...args: unknown[]) => unknown) =>
  typeof value === 'function' && isProxy(value);

/** A method of a Python object, called */
const method = (object: Proxy, name: string, ...args: unknown[]): unknown => {
  const found: unknown = Reflect.get(object, name);

  return typeof found === 'function' ? Reflect.apply(found, object, args) : undefined;
};

/** `anywidget` as the sandbox plays it: traits observed and sent, messages sent and delivered */
const ANYWIDGET = `"""anywidget played by the sandbox: its traits and messages through isard_sandbox, the page's module"""
import json

import isard_sandbox
import traitlets


class AnyWidget(traitlets.HasTraits):
    def __init__(self, **kwargs):
        super().__init__(**kwargs)
        self._handlers = []
        self.observe(self._changed)

    def _changed(self, change):
        if self.trait_metadata(change["name"], "sync"):
            isard_sandbox.trait(change["name"], json.dumps(change["new"], default=str))

    def on_msg(self, callback):
        self._handlers.append(callback)

    def send(self, content, buffers=None):
        isard_sandbox.send(json.dumps(content, default=str))

    def _deliver(self, text):
        content = json.loads(text)
        for handler in list(self._handlers):
            handler(self, content, None)

    def _set(self, name, text):
        setattr(self, name, json.loads(text))
`;

/** Run once Pyodide is there: requests through the browser, the map a namespace made */
const SETUP = `
import json

from pyodide.http import open_url

import isard_map._geoplateforme as _geoplateforme
import isard_map._ogcapi as _ogcapi


def _fetch_json(url):
    return json.loads(open_url(url).read())


_geoplateforme.fetch_json = _fetch_json
_ogcapi.fetch_json = _fetch_json


def _sandbox_state(namespace):
    """The last map the script made, and its state for the widget (JSON); None without one"""
    from isard_map import Map

    maps = [value for value in namespace.values() if isinstance(value, Map)]
    if not maps:
        return None
    m = maps[-1]
    state = {"options": m.options, "layers": m.layers, "camera": m.camera, "height": "100%"}
    return [m, json.dumps(state, default=str)]
`;

/** What the page of a run is told, and what the console gets */
export interface PythonHandlers {
  /** A message of the map's Python to its page */
  send(message: unknown): void;
  /** A trait of the map changed by its Python */
  trait(name: string, value: unknown): void;
  print(text: string, level: 'log' | 'error'): void;
}

let handlers: PythonHandlers | undefined;
let loading: Promise<Pyodide> | undefined;

/** Pyodide with isard-map in it, loaded once (`files`: its modules by name) */
const loadPython = (files: Record<string, string>): Promise<Pyodide> => {
  loading ??= (async () => {
    const script = document.createElement('script');

    script.src = `${BASE}pyodide.js`;
    await new Promise((resolve, reject) => {
      script.onload = resolve;
      script.onerror = () => reject(new Error('Python could not be loaded (cdn.jsdelivr.net)'));
      document.head.append(script);
    });

    const load: unknown = Reflect.get(globalThis, 'loadPyodide');

    if (typeof load !== 'function') throw new Error('Python did not start');

    const py: unknown = await load({ indexURL: BASE });

    if (!isPyodide(py)) throw new Error('Python did not start');
    py.setStdout({ batched: (text) => handlers?.print(text, 'log') });
    py.setStderr({ batched: (text) => handlers?.print(text, 'error') });
    py.registerJsModule('isard_sandbox', {
      send: (text: string) => handlers?.send(JSON.parse(text)),
      trait: (name: string, text: string) => handlers?.trait(name, JSON.parse(text)),
    });
    // traitlets, which isard-map's widget is made of, from Pyodide's packages or PyPI
    await py.loadPackage('micropip');
    await py.runPythonAsync("import micropip\nawait micropip.install('traitlets')");
    py.FS.mkdirTree('/home/pyodide/isard_map');
    Object.entries(files).forEach(([name, text]) => {
      py.FS.writeFile(`/home/pyodide/isard_map/${name}`, text);
    });
    py.FS.writeFile('/home/pyodide/anywidget.py', ANYWIDGET);
    await py.runPythonAsync(SETUP);

    return py;
  })();
  loading.catch(() => {
    loading = undefined;
  });

  return loading;
};

/** A module Pyodide has but has not loaded, from the error of an import (isard-map imports geopandas only when a
 * function needs it, out of sight of `loadPackagesFromImports`) */
const missing = (error: unknown): string | undefined =>
  /No module named '([\w.]+)'[\s\S]*included in the Pyodide distribution/.exec(String(error))?.[1]?.split('.')[0];

/** Runs `run`, again after loading the modules of Pyodide's it found missing (a few at most) */
const withPackages = async (py: Pyodide, run: () => Promise<unknown>, tries = 3): Promise<unknown> => {
  try {
    return await run();
  } catch (error) {
    const name = missing(error);

    if (!name || tries === 0) throw error;
    handlers?.print(`Loading ${name}…`, 'log');
    await py.loadPackage(name);

    return withPackages(py, run, tries - 1);
  }
};

/** A run of a Python script: its map's state, and its map to talk to */
export interface PythonRun {
  /** The widget's traits: options, layers, camera, height */
  state: Record<string, unknown>;
  /** A message of the page to the map's Python (ready, a click, an answer) */
  deliver(message: unknown): void;
  /** A trait the page set (the camera) */
  set(name: string, value: unknown): void;
  dispose(): void;
}

/** Runs a script; its map's run, undefined when it made none (`files`: isard-map's modules, loaded the first time) */
export const runPython = async (
  code: string,
  files: Record<string, string>,
  on: PythonHandlers,
): Promise<PythonRun | undefined> => {
  const py = await loadPython(files);

  handlers = on;
  await py.loadPackagesFromImports(code);

  const dict = py.globals.get('dict');
  const namespace = isCallable(dict) ? dict() : undefined;

  if (!isProxy(namespace)) throw new Error('Python could not make a namespace');
  method(namespace, 'set', '__name__', '__main__');
  // Its last line's value left out: a notebook shows the map of a last `m`, which Pyodide would hand to JavaScript and
  // await there (never answered)
  await withPackages(py, () => py.runPythonAsync(`${code}\nNone\n`, { globals: namespace }));

  const stateOf = py.globals.get('_sandbox_state');
  const found = isCallable(stateOf) ? stateOf(namespace) : undefined;
  const [map, json] = isProxy(found) ? [method(found, 'get', 0), method(found, 'get', 1)] : [];

  if (!isProxy(map) || typeof json !== 'string') return undefined;

  return {
    state: JSON.parse(json),
    deliver: (message) => {
      method(map, '_deliver', JSON.stringify(message));
    },
    set: (name, value) => {
      method(map, '_set', name, JSON.stringify(value));
    },
    dispose: () => {
      map.destroy();
      if (isProxy(found)) found.destroy();
      namespace.destroy();
    },
  };
};
