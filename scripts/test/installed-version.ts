import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/** The version of an npm package installed here, for the provenance of a fixture made with it */
export const installedVersion = (name: string): string => {
  const manifest: { version: string } = JSON.parse(
    readFileSync(join(import.meta.dir, '../../node_modules', name, 'package.json'), 'utf8'),
  );

  return manifest.version;
};
