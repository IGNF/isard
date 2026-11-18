/**
 * Monaco, the editor of VS Code, for the sandbox: loaded from jsDelivr at a fixed version when the sandbox opens (its
 * AMD build, its workers through a script of the page's origin), never bundled with the site. Typed here by the part
 * the sandbox uses
 */

/** Monaco's version, fixed */
const VERSION = '0.52.2';
const BASE = `https://cdn.jsdelivr.net/npm/monaco-editor@${VERSION}/min`;

export interface Uri {
  /** Its path (`/examples/…`) */
  path: string;
  toString(): string;
}

/** A range of lines and columns, from 1 */
export interface Range {
  startLineNumber: number;
  startColumn: number;
  endLineNumber: number;
  endColumn: number;
}

export interface Model {
  uri: Uri;
  getValue(): string;
  setValue(value: string): void;
  getLineCount(): number;
  getLineMaxColumn(line: number): number;
  getFullModelRange(): Range;
  /** Edits kept in the undo stack */
  pushEditOperations(before: unknown[], edits: { range: Range; text: string }[], after: () => null): unknown;
  dispose(): void;
}

export interface Editor {
  setModel(model: Model): void;
  getModel(): Model | null;
  addCommand(keybinding: number, handler: () => void): void;
  /** What lies under a point of the page: its line and column in the text */
  getTargetAtClientPoint(x: number, y: number): { position: { lineNumber: number; column: number } | null } | null;
  focus(): void;
  layout(): void;
  dispose(): void;
}

interface TypeScriptWorker {
  getEmitOutput(fileName: string): Promise<{ outputFiles: { name: string; text: string }[] }>;
}

export interface Monaco {
  Uri: { parse(value: string): Uri };
  Range: new (startLine: number, startColumn: number, endLine: number, endColumn: number) => Range;
  KeyMod: { CtrlCmd: number };
  KeyCode: { Enter: number; KeyS: number };
  editor: {
    create(element: HTMLElement, options: Record<string, unknown>): Editor;
    createModel(value: string, language: string, uri: Uri): Model;
    getModel(uri: Uri): Model | null;
    setTheme(theme: string): void;
  };
  languages: {
    typescript: {
      typescriptDefaults: {
        setCompilerOptions(options: Record<string, unknown>): void;
        addExtraLib(content: string, path: string): void;
        setEagerModelSync(value: boolean): void;
        setDiagnosticsOptions(options: Record<string, unknown>): void;
      };
      ScriptTarget: { ESNext: number };
      ModuleKind: { ESNext: number };
      ModuleResolutionKind: { NodeJs: number };
      JsxEmit: { ReactJSX: number };
      getTypeScriptWorker(): Promise<(...uris: Uri[]) => Promise<TypeScriptWorker>>;
    };
  };
}

const isMonaco = (value: unknown): value is Monaco =>
  typeof value === 'object' &&
  value !== null &&
  typeof Reflect.get(Reflect.get(value, 'editor') ?? {}, 'create') === 'function';

/** The AMD loader's `require`, as Monaco's loader sets it on the page */
type AmdRequire = ((modules: string[], loaded: (module: unknown) => void, failed: (error: unknown) => void) => void) & {
  config(options: Record<string, unknown>): void;
};

const isAmdRequire = (value: unknown): value is AmdRequire =>
  typeof value === 'function' && typeof Reflect.get(value, 'config') === 'function';

let loading: Promise<Monaco> | undefined;

/** Monaco, loaded once */
export const loadMonaco = (): Promise<Monaco> => {
  loading ??= new Promise<Monaco>((resolve, reject) => {
    // Its workers from another origin: a script of the page's origin that loads them
    Reflect.set(globalThis, 'MonacoEnvironment', {
      getWorkerUrl: () =>
        `data:text/javascript;charset=utf-8,${encodeURIComponent(
          `self.MonacoEnvironment = { baseUrl: '${BASE}/' }; importScripts('${BASE}/vs/base/worker/workerMain.js');`,
        )}`,
    });

    const script = document.createElement('script');

    script.src = `${BASE}/vs/loader.js`;
    script.onerror = () => reject(new Error('the editor could not be loaded (cdn.jsdelivr.net)'));
    script.onload = () => {
      const amd: unknown = Reflect.get(globalThis, 'require');

      if (!isAmdRequire(amd)) {
        reject(new Error("the editor's loader is not there"));

        return;
      }
      amd.config({ paths: { vs: `${BASE}/vs` } });
      amd(
        ['vs/editor/editor.main'],
        () => {
          const monaco: unknown = Reflect.get(globalThis, 'monaco');

          if (isMonaco(monaco)) resolve(monaco);
          else reject(new Error('the editor did not start'));
        },
        reject,
      );
    };
    document.head.append(script);
  });

  return loading;
};
