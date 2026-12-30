<script setup lang="ts">
import { withBase } from 'vitepress';
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import { CATEGORIES } from '../../examples/catalog.ts';
import { data } from '../../examples/gallery.data.ts';
import { type Brick, CURATED, groupsOf, isBrick, withImports, withSpec } from './sandbox/bricks.ts';
import { type Editor, loadMonaco, type Model, type Monaco } from './sandbox/monaco.ts';
import { type PythonRun, runPython } from './sandbox/python.ts';
import {
  absoluteImports,
  decodeFiles,
  encodeFiles,
  isPythonMessage,
  isSandboxMessage,
  isSandboxProject,
  pythonPage,
  runPage,
  type SandboxProject,
} from './sandbox/run.ts';

/**
 * The sandbox: an example's code in an editor (Monaco, isard's types in it), run in a page beside it as the site's
 * copy of the example runs (the package as it is built, its data read from the site). Its files changed are carried by
 * a link (`#example=…&code=…`); the code of a link is shown, and runs once Run is pressed
 */

/** The versions the sandbox runs, as the address and the projects name them, and as the catalog does */
const VERSIONS = [
  ['typescript', 'TypeScript'],
  ['react', 'React'],
  ['element', 'Web component'],
  ['python', 'Python'],
] as const;

type Version = (typeof VERSIONS)[number][0];

const isVersion = (value: string | null): value is Version => VERSIONS.some(([v]) => v === value);

const slug = ref('basic');
const version = ref<Version>('typescript');
const project = shallowRef<SandboxProject>();
/** The file shown, a path of `examples/` */
const shown = ref('');
const status = ref('Loading the editor…');
/** The code came from a link: run when asked only */
const fromLink = ref(false);
const logs = ref<{ level: string; text: string }[]>([]);
const copied = ref(false);
/** The palette of bricks shown */
const palette = ref(false);
/** The bricks: those read from the examples' code (the site's `bricks.json`), with the page's own */
const bricks = shallowRef<readonly Brick[]>(CURATED);
const brickGroups = computed(() => groupsOf(bricks.value));
const editorElement = ref<HTMLElement>();
const viewElement = ref<HTMLElement>();

let monaco: Monaco | undefined;
let editor: Editor | undefined;
let models: Model[] = [];
let blobs: string[] = [];
let frame: HTMLIFrameElement | undefined;
let isardImports: Record<string, string> = {};
/** The Python of the last Python run, and isard-map's modules for Pyodide (loaded with the first) */
let python: PythonRun | undefined;
let pythonModules: Record<string, string> | undefined;
/** The openings asked so far: an answer that comes after a later opening is left */
let openings = 0;

const example = computed(() => data.examples.find((e) => e.slug === slug.value));
/** The example's versions the sandbox runs */
const versions = computed(() =>
  VERSIONS.filter(([, name]) => example.value?.versions.some((v) => v === name) ?? name === 'TypeScript'),
);
const groups = computed(() =>
  CATEGORIES.map((category) => ({
    category,
    examples: data.examples.filter((e) => e.category === category && e.versions.includes('TypeScript')),
  })).filter((g) => g.examples.length > 0),
);
const files = computed(() => Object.keys(project.value?.files ?? {}));

const at = (path: string) => new URL(withBase(path), location.href).href;
const uriOf = (path: string) => `file:///examples/${path}`;

/** The address's example, version and code */
const fromAddress = () => {
  const params = new URLSearchParams(location.hash.slice(1));

  return {
    slug: params.get('example') ?? 'basic',
    version: ((v) => (isVersion(v) ? v : 'typescript'))(params.get('version')),
    code: params.get('code') ?? undefined,
  };
};

/** The example in the address, its code only if `code` */
const toAddress = (code?: string) => {
  const params = new URLSearchParams({ example: slug.value });

  if (version.value !== 'typescript') params.set('version', version.value);
  if (code) params.set('code', code);
  history.replaceState(history.state, '', `#${params.toString()}`);
};

/** The editor's language of a file */
const languageOf = (path: string) => {
  if (path.endsWith('.py')) return 'python';

  return path.endsWith('.json') ? 'json' : 'typescript';
};

/** Opens an example, its files changed by a link's `changed` */
const open = async (changed?: Record<string, string>) => {
  const m = monaco;

  if (!m || !editor) return;

  status.value = 'Opening…';
  openings += 1;

  const opening = openings;
  const response = await fetch(withBase(`/sandbox/examples/${slug.value}.${version.value}.json`));
  const opened: unknown = response.ok ? await response.json() : undefined;

  if (opening !== openings) return;
  if (!isSandboxProject(opened)) {
    status.value = `No sandbox for ${slug.value}`;

    return;
  }
  models.forEach((model) => {
    model.dispose();
  });
  models = Object.entries(opened.files).map(([path, text]) =>
    m.editor.createModel(changed?.[path] ?? text, languageOf(path), m.Uri.parse(uriOf(path))),
  );
  project.value = opened;
  show(opened.entry);
  status.value = '';
  if (!changed) await run();
};

const show = (path: string) => {
  const model = models.find((m) => m.uri.toString() === uriOf(path));

  if (model && editor) {
    editor.setModel(model);
    shown.value = path;
  }
};

/** The editor's files as JavaScript, by their path */
const compiled = async (): Promise<Record<string, string>> => {
  if (!monaco) return {};

  const worker = await monaco.languages.typescript.getTypeScriptWorker();
  const scripts = models.filter((m) => !m.uri.path.endsWith('.json'));
  const client = await worker(...scripts.map((m) => m.uri));
  // A JSON file imported (`import description from './map.json'`): a module of its value, as a bundler makes it
  const json = models
    .filter((m) => m.uri.path.endsWith('.json'))
    .map((m) => [
      m.uri.toString().slice('file:///examples/'.length),
      `export default ${m.getValue().trim() || 'null'};`,
    ]);
  const outputs = await Promise.all(
    scripts.map(async (m) => {
      const out = await client.getEmitOutput(m.uri.toString());

      return [
        m.uri.toString().slice('file:///examples/'.length),
        out.outputFiles.find((f) => f.name.endsWith('.js'))?.text ?? '',
      ];
    }),
  );

  return Object.fromEntries([...outputs, ...json]);
};

/** A new page for the run, in place of the last; its blobs revoked when it goes. It has the site's origin (no `sandbox`
 * attribute): its modules are blobs of this page. The site holds no session nor secret, and a link's code runs only once
 * Run is pressed */
const replaceFrame = (title: string, page: string, made: string[]) => {
  const next = document.createElement('iframe');

  next.title = title;
  next.allow = 'fullscreen; xr-spatial-tracking';
  next.srcdoc = page;
  frame?.remove();
  blobs.forEach((b) => {
    URL.revokeObjectURL(b);
  });
  blobs = made;
  frame = next;
  viewElement.value?.append(next);
};

const log = (level: string, text: string) => {
  logs.value = [...logs.value.slice(-49), { level, text }];
};

/** The script in Pyodide, its map drawn by the notebook widget's own script in the run's page */
const runPythonScript = async (opened: SandboxProject) => {
  status.value = python ? 'Running…' : 'Loading Python (once, some 10 MB)…';
  python?.dispose();
  python = undefined;

  pythonModules ??= await fetch(withBase('/sandbox/python.json')).then((r) => r.json());

  const files = pythonModules ?? {};
  const code = models.find((m) => m.uri.toString() === uriOf(opened.entry))?.getValue() ?? '';
  const post = (data: unknown) => frame?.contentWindow?.postMessage(data, '*');

  let made: PythonRun | undefined;

  try {
    made = await runPython(code, files, {
      send: (message) => post({ sandboxPython: 'msg', message }),
      trait: (name, value) => post({ sandboxPython: 'trait', name, value }),
      print: (text, level) => log(level, text),
    });
  } catch (error) {
    log('error', error instanceof Error ? error.message : String(error));
  }
  // Another example opened meanwhile: the page is its own
  if (project.value !== opened) {
    made?.dispose();

    return;
  }
  python = made;
  if (python) replaceFrame(opened.title, pythonPage(at('/live/python/live/widget.js'), python.state), []);
  else log('warn', 'The script made no map (an isard_map.Map)');
  status.value = '';
};

/** Runs the files in a new page: its modules given by the import map, its styles and data read from the site */
const run = async () => {
  const opened = project.value;

  if (!opened || !viewElement.value) return;

  fromLink.value = false;
  logs.value = [];
  if (version.value === 'python') {
    await runPythonScript(opened);

    return;
  }
  status.value = 'Running…';

  const live = at('/live/');
  const scripts = await compiled();

  // Another example opened meanwhile: the page is its own
  if (project.value !== opened) return;

  const modules = Object.entries(scripts).map(([path, code]) => {
    const url = new URL(path, live).href;
    const blob = URL.createObjectURL(new Blob([absoluteImports(code, url)], { type: 'text/javascript' }));

    return [url, blob] as const;
  });
  const entry = new URL(opened.entry, live).href;
  const page = runPage(
    opened.page,
    new URL('.', entry).href,
    { ...isardImports, ...Object.fromEntries(modules) },
    entry,
  );

  replaceFrame(
    opened.title,
    page,
    modules.map(([, blob]) => blob),
  );
  status.value = '';
};

/** The palette is for the versions whose code has the map as `map` (TypeScript, the web component's script) */
const bricksHere = computed(() => version.value === 'typescript' || version.value === 'element');
/** The file shown is a map's description in JSON: a brick adds its place in it */
const describing = computed(() => shown.value.endsWith('.json'));
/** What drags a brick, its index in `bricks` */
const BRICK_TYPE = 'application/x-isard-brick';

/**
 * A brick into the file shown, then the map run again: in a description shown in JSON, its place there (a layer, a
 * control, settings of the scene); else its code on lines of its own before `line` (where it was dropped), at the end
 * without one (after the map is made), what it imports from isard added
 */
const addBrick = async (brick: Brick, line?: number) => {
  const m = monaco;
  const model = editor?.getModel();

  if (!m || !editor || !model) return;
  if (describing.value) {
    if (!brick.spec) return;
    model.pushEditOperations(
      [],
      [{ range: model.getFullModelRange(), text: withSpec(model.getValue(), brick.spec) }],
      () => null,
    );
  } else {
    const end = model.getLineCount();
    const at = line ?? end + 1;
    const text = at > end ? `\n${brick.code}\n` : `${brick.code}\n`;
    const place = Math.min(at, end);
    const column = at > end ? model.getLineMaxColumn(end) : 1;

    model.pushEditOperations([], [{ range: new m.Range(place, column, place, column), text }], () => null);

    const imported = withImports(model.getValue(), brick.imports);

    if (imported !== model.getValue()) {
      model.pushEditOperations([], [{ range: model.getFullModelRange(), text: imported }], () => null);
    }
  }
  editor.focus();
  await run();
};

const dragBrick = (brick: Brick, event: DragEvent) => {
  event.dataTransfer?.setData(BRICK_TYPE, String(bricks.value.indexOf(brick)));
  if (event.dataTransfer) event.dataTransfer.effectAllowed = 'copy';
};

/** A brick dropped on the editor: added at the line under the pointer, in place of the editor's own drop of text */
const dropBrick = (event: DragEvent) => {
  const index = event.dataTransfer?.getData(BRICK_TYPE);
  const brick = index ? bricks.value[Number(index)] : undefined;

  if (!brick || !editor) return;
  event.preventDefault();
  event.stopPropagation();

  const target = editor.getTargetAtClientPoint(event.clientX, event.clientY);

  void addBrick(brick, target?.position?.lineNumber);
};

const overEditor = (event: DragEvent) => {
  if (event.dataTransfer?.types.includes(BRICK_TYPE)) {
    event.preventDefault();
    event.dataTransfer.dropEffect = 'copy';
  }
};

/** The original files back */
const reset = async () => {
  toAddress();
  await open();
};

/** A link to the files as they are: those changed, compressed in its address; copied */
const share = async () => {
  const opened = project.value;

  if (!opened) return;

  const changed = Object.fromEntries(
    models
      .map((m) => [m.uri.toString().slice('file:///examples/'.length), m.getValue()] as const)
      .filter(([path, text]) => opened.files[path] !== text),
  );

  toAddress(Object.keys(changed).length > 0 ? await encodeFiles(changed) : undefined);
  try {
    await navigator.clipboard.writeText(location.href);
    copied.value = true;
    setTimeout(() => {
      copied.value = false;
    }, 1600);
  } catch {
    // No clipboard here: the address holds the link
  }
};

const pick = async () => {
  if (!versions.value.some(([v]) => v === version.value)) version.value = 'typescript';
  toAddress();
  await open();
};

/** The page's errors and its console's warnings and errors, under the editor */
const listen = (event: MessageEvent) => {
  if (event.source !== frame?.contentWindow) return;
  if (isSandboxMessage(event.data)) log(event.data.level, event.data.text);
  // A Python run's page: the widget's messages and the traits it sets, to the map's Python
  if (isPythonMessage(event.data) && python) {
    const { sandboxPython, message, name, value } = event.data;

    try {
      if (sandboxPython === 'send') python.deliver(message);
      if (sandboxPython === 'set' && name) python.set(name, value);
    } catch (error) {
      log('error', error instanceof Error ? error.message : String(error));
    }
  }
};

/** Another example or link in the address (followed from a page, typed): opened */
const followAddress = async () => {
  const asked = fromAddress();
  const changed = asked.code ? await decodeFiles(asked.code) : undefined;

  if (asked.slug === slug.value && asked.version === version.value && !changed) return;
  slug.value = data.examples.some((e) => e.slug === asked.slug) ? asked.slug : 'basic';
  version.value = asked.version;
  fromLink.value = changed !== undefined;
  await open(changed);
};
const onHashChange = () => {
  void followAddress();
};

const dark = () => document.documentElement.classList.contains('dark');
/** The editor following the site's theme; made once mounted (the page is rendered on the server first, without it) */
let themes: MutationObserver | undefined;

onMounted(async () => {
  const asked = fromAddress();

  slug.value = data.examples.some((e) => e.slug === asked.slug) ? asked.slug : 'basic';
  version.value = asked.version;
  window.addEventListener('message', listen);
  window.addEventListener('hashchange', onHashChange);
  themes = new MutationObserver(() => monaco?.editor.setTheme(dark() ? 'vs-dark' : 'vs'));
  themes.observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });

  try {
    const [loaded, imports, types, read] = await Promise.all([
      loadMonaco(),
      fetch(withBase('/sandbox/imports.json')).then((r) => r.json()),
      fetch(withBase('/sandbox/types.json')).then((r) => r.json()),
      fetch(withBase('/sandbox/bricks.json'))
        .then((r): Promise<unknown> => (r.ok ? r.json() : Promise.resolve([])))
        .catch(() => []),
    ]);
    const ts = loaded.languages.typescript;

    monaco = loaded;
    bricks.value = [...CURATED, ...(Array.isArray(read) ? read.filter(isBrick) : [])];
    isardImports = Object.fromEntries(
      Object.entries(imports).map(([name, path]) => [name, at(`/sandbox/${String(path)}`)]),
    );
    ts.typescriptDefaults.setCompilerOptions({
      target: ts.ScriptTarget.ESNext,
      module: ts.ModuleKind.ESNext,
      moduleResolution: ts.ModuleResolutionKind.NodeJs,
      jsx: ts.JsxEmit.ReactJSX,
      strict: true,
      skipLibCheck: true,
      allowNonTsExtensions: true,
    });
    // The examples import their files with their extension (`'../shared/page.ts'`), as Bun and Vite take them
    ts.typescriptDefaults.setDiagnosticsOptions({ diagnosticCodesToIgnore: [2691, 5097] });
    ts.typescriptDefaults.setEagerModelSync(true);
    Object.entries(types).forEach(([path, text]) => {
      ts.typescriptDefaults.addExtraLib(String(text), `file:///node_modules/${path}`);
    });
    if (!editorElement.value) return;
    editor = loaded.editor.create(editorElement.value, {
      automaticLayout: true,
      fontSize: 13,
      minimap: { enabled: false },
      scrollBeyondLastLine: false,
      tabSize: 2,
      theme: dark() ? 'vs-dark' : 'vs',
    });
    editor.addCommand(loaded.KeyMod.CtrlCmd | loaded.KeyCode.Enter, () => {
      void run();
    });

    const changed = asked.code ? await decodeFiles(asked.code) : undefined;

    fromLink.value = changed !== undefined;
    await open(changed);
  } catch (error) {
    status.value = error instanceof Error ? error.message : String(error);
  }
});

onBeforeUnmount(() => {
  window.removeEventListener('message', listen);
  window.removeEventListener('hashchange', onHashChange);
  themes?.disconnect();
  blobs.forEach((b) => {
    URL.revokeObjectURL(b);
  });
  models.forEach((m) => {
    m.dispose();
  });
  python?.dispose();
  editor?.dispose();
});
</script>

<template>
  <div class="sandbox">
    <div class="bar">
      <select v-model="slug" aria-label="Example" @change="pick">
        <optgroup v-for="group in groups" :key="group.category" :label="group.category">
          <option v-for="e in group.examples" :key="e.slug" :value="e.slug">{{ e.title }}</option>
        </optgroup>
      </select>
      <div class="versions" role="group" aria-label="Version">
        <button
          v-for="[v, label] in versions"
          :key="v"
          type="button"
          :class="{ on: version === v }"
          @click="version = v; pick()"
        >
          {{ label }}
        </button>
      </div>
      <button type="button" class="run" title="Run (Ctrl or ⌘ + Enter)" @click="run">▶ Run</button>
      <button type="button" @click="reset">Reset</button>
      <button type="button" @click="share">{{ copied ? 'Link copied' : 'Share' }}</button>
      <button
        v-if="bricksHere"
        type="button"
        :class="{ on: palette }"
        title="What isard does, to drag into the code or add with a click"
        @click="palette = !palette"
      >
        Bricks
      </button>
      <a class="page" :href="withBase(`/examples/${slug}`)">The example's page</a>
      <span v-if="status" class="status">{{ status }}</span>
    </div>
    <p v-if="fromLink" class="notice">
      This code comes from a link: read it, then <button type="button" @click="run">run it</button>.
    </p>
    <div class="panes">
      <section class="code">
        <div v-if="files.length > 1" class="tabs" role="tablist">
          <button
            v-for="path in files"
            :key="path"
            type="button"
            role="tab"
            :aria-selected="path === shown"
            :class="{ on: path === shown }"
            @click="show(path)"
          >
            {{ path.split('/').at(-1) }}
          </button>
        </div>
        <div class="workspace">
          <aside v-if="palette && bricksHere" class="palette" aria-label="Bricks">
            <p class="hint">
              {{
                describing
                  ? 'Click: added to the description.'
                  : 'Drag into the code, or click: added at the end. The map runs again.'
              }}
            </p>
            <section v-for="g in brickGroups" :key="g.group">
              <h3>{{ g.group }}</h3>
              <button
                v-for="brick in g.bricks"
                :key="brick.title"
                type="button"
                :draggable="!describing"
                :disabled="describing && !brick.spec"
                :title="describing && !brick.spec ? 'Not a part of a map\'s description' : brick.code"
                @dragstart="dragBrick(brick, $event)"
                @click="addBrick(brick)"
              >
                {{ brick.title }}
              </button>
            </section>
          </aside>
          <div ref="editorElement" class="editor" @dragover.capture="overEditor" @drop.capture="dropBrick" />
        </div>
        <ol v-if="logs.length > 0" class="logs" aria-label="The page's errors and warnings">
          <li v-for="(log, i) in logs" :key="i" :class="log.level">{{ log.text }}</li>
        </ol>
      </section>
      <section ref="viewElement" class="view" />
    </div>
  </div>
</template>

<style scoped>
.sandbox {
  display: flex;
  flex-direction: column;
  height: calc(100vh - var(--vp-nav-height));
  height: calc(100dvh - var(--vp-nav-height));
}
.bar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  padding: 8px 12px;
  border-bottom: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
  font-size: 13px;
}
.bar select {
  max-width: 260px;
  padding: 4px 8px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 6px;
  background: var(--vp-c-bg);
}
.bar button,
.notice button {
  padding: 3px 10px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 6px;
}
.bar button:hover {
  border-color: var(--vp-c-brand-1);
}
.versions {
  display: flex;
}
.versions button {
  border-radius: 0;
}
.versions button:first-child {
  border-radius: 6px 0 0 6px;
}
.versions button:last-child {
  border-radius: 0 6px 6px 0;
}
.versions button.on {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
}
.bar .run {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-1);
  color: var(--vp-c-white);
  font-weight: 600;
}
.page {
  margin-left: auto;
}
.status {
  color: var(--vp-c-text-2);
}
.notice {
  margin: 0;
  padding: 8px 12px;
  background: var(--vp-c-warning-soft);
  font-size: 13px;
}
.panes {
  display: grid;
  flex: 1;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  min-height: 0;
}
.code {
  display: flex;
  flex-direction: column;
  min-height: 0;
  border-right: 1px solid var(--vp-c-divider);
}
.tabs {
  display: flex;
  overflow-x: auto;
  border-bottom: 1px solid var(--vp-c-divider);
  font-size: 12px;
}
.tabs button {
  padding: 6px 12px;
  border-right: 1px solid var(--vp-c-divider);
  color: var(--vp-c-text-2);
  white-space: nowrap;
}
.tabs button.on {
  background: var(--vp-c-bg-soft);
  color: var(--vp-c-text-1);
}
.workspace {
  display: flex;
  flex: 1;
  min-height: 0;
}
.palette {
  flex: 0 0 200px;
  overflow-y: auto;
  padding: 8px;
  border-right: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
  font-size: 12px;
}
.palette .hint {
  margin: 0 0 8px;
  color: var(--vp-c-text-2);
}
.palette h3 {
  margin: 10px 0 4px;
  font-size: 12px;
  color: var(--vp-c-text-2);
}
.palette button {
  display: block;
  width: 100%;
  margin: 3px 0;
  padding: 4px 8px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 6px;
  background: var(--vp-c-bg);
  text-align: left;
  cursor: grab;
}
.palette button:hover:not(:disabled) {
  border-color: var(--vp-c-brand-1);
}
.palette button:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
.bar button.on {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
}
.editor {
  flex: 1;
  min-width: 0;
  min-height: 0;
}
.logs {
  max-height: 30%;
  margin: 0;
  padding: 6px 12px;
  overflow: auto;
  border-top: 1px solid var(--vp-c-divider);
  font: 12px/1.5 var(--vp-font-family-mono);
  list-style: none;
  white-space: pre-wrap;
}
.logs .error {
  color: var(--vp-c-danger-1);
}
.logs .log {
  color: var(--vp-c-text-2);
}
.logs .warn {
  color: var(--vp-c-warning-1);
}
.view {
  position: relative;
  min-height: 0;
  background: #f2f2f0;
}
.view :deep(iframe) {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  border: 0;
}
/* A phone: the page over the code */
@media (max-width: 800px) {
  .panes {
    grid-template-columns: 1fr;
    grid-template-rows: 1fr 1fr;
  }
  .view {
    order: -1;
  }
  .code {
    border-right: 0;
    border-top: 1px solid var(--vp-c-divider);
  }
}
</style>
