/**
 * The gallery's data, read when the site is built (a VitePress data loader): each example of the catalog with the
 * versions it is written in, whether it has a thumbnail, what it calls and the services it reads (`calls.json`)
 */
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { EXAMPLES, type Example } from './catalog.ts';

/** The languages an example is written in, as the code groups name them */
export const VERSIONS = ['TypeScript', 'React', 'Python', 'React Native', 'Web component'] as const;
export type Version = (typeof VERSIONS)[number];

export interface GalleryExample extends Example {
  versions: Version[];
  /** Its thumbnail in `docs/public/thumbs` */
  thumb: boolean;
  /** isard's functions it calls, and the services its data comes from */
  api: string[];
  services: string[];
  /** Came with the latest release, or after it */
  isNew: boolean;
  /** Its versions StackBlitz runs (their projects written by scripts/docs/stackblitz.ts) */
  stackblitz: ('typescript' | 'react' | 'element')[];
}

export interface Gallery {
  examples: GalleryExample[];
  /** isard's version the site documents */
  version: string;
}

declare const data: Gallery;

export { data };

const root = join(import.meta.dirname, '../..');
const at = (path: string) => existsSync(join(root, path));

/** Where each version of an example lives */
const files: Record<Version, (slug: string) => string> = {
  TypeScript: (slug) => `examples/${slug}/main.ts`,
  React: (slug) => `examples/react/${slug}/main.tsx`,
  Python: (slug) => `examples/python/${slug}.py`,
  'React Native': (slug) => `examples/react-native/${slug}/main.tsx`,
  'Web component': (slug) => `examples/element/${slug}/main.ts`,
};

const isStrings = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((v) => typeof v === 'string');

export default {
  watch: ['./catalog.ts', './calls.json', '../public/thumbs/*.webp', '../public/stackblitz/**/*.json'],
  load(): Gallery {
    const calls: unknown = JSON.parse(readFileSync(join(root, 'docs/examples/calls.json'), 'utf8'));
    const { version }: { version: string } = JSON.parse(
      readFileSync(join(root, 'packages/typescript/package.json'), 'utf8'),
    );
    const callsOf = (slug: string, key: 'api' | 'services'): string[] => {
      const entry = typeof calls === 'object' && calls !== null ? Reflect.get(calls, slug) : undefined;
      const value: unknown = typeof entry === 'object' && entry !== null ? Reflect.get(entry, key) : undefined;

      return isStrings(value) ? value : [];
    };

    return {
      version,
      examples: EXAMPLES.map((example) => ({
        ...example,
        versions: VERSIONS.filter((v) => at(files[v](example.slug))),
        thumb: at(`docs/public/thumbs/${example.slug}.webp`),
        api: callsOf(example.slug, 'api'),
        services: callsOf(example.slug, 'services'),
        isNew: example.since === undefined || example.since === version,
        stackblitz: (['typescript', 'react', 'element'] as const).filter((v) =>
          at(`docs/public/stackblitz/${example.slug}/${v}.json`),
        ),
      })),
    };
  },
};
