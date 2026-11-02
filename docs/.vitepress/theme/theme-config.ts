import type { DefaultTheme } from 'vitepress';

/** The default theme's configuration and what the site's components read from it */
export interface ThemeConfig extends DefaultTheme.Config {
  /** The repository the site links to (`DOCS_REPO`): the architecture diagram's links to the sources */
  repo: string;
}
