/**
 * An example opened in StackBlitz: its project (`/stackblitz/<slug>/<version>.json`, written by
 * scripts/docs/stackblitz.ts) posted to stackblitz.com in a new tab, which installs isard from npm and runs it with Vite
 */
import { withBase } from 'vitepress';

/** The versions StackBlitz runs, as the projects are named */
export type StackBlitzVersion = 'typescript' | 'react' | 'element';

interface Project {
  title: string;
  description: string;
  template: string;
  open: string;
  files: Record<string, string>;
}

const isProject = (value: unknown): value is Project =>
  typeof value === 'object' &&
  value !== null &&
  typeof Reflect.get(value, 'title') === 'string' &&
  typeof Reflect.get(value, 'files') === 'object';

/** A field of the posted form */
const field = (form: HTMLFormElement, name: string, value: string) => {
  const input = document.createElement('input');

  input.type = 'hidden';
  input.name = name;
  input.value = value;
  form.append(input);
};

/** The project's URL on the site, for a link's `href` and to know whether there is one */
export const projectUrl = (slug: string, version: StackBlitzVersion): string =>
  withBase(`/stackblitz/${slug}/${version}.json`);

/** Posts an example's project to StackBlitz (its POST API: no SDK), in a new tab */
export const openInStackBlitz = async (slug: string, version: StackBlitzVersion): Promise<void> => {
  const response = await fetch(projectUrl(slug, version));
  const project: unknown = response.ok ? await response.json() : undefined;

  if (!isProject(project)) throw new Error(`no StackBlitz project for ${slug} (${version})`);

  const form = document.createElement('form');

  form.method = 'POST';
  form.target = '_blank';
  form.action = `https://stackblitz.com/run?file=${encodeURIComponent(project.open)}`;
  form.style.display = 'none';
  field(form, 'project[title]', project.title);
  field(form, 'project[description]', project.description);
  field(form, 'project[template]', project.template);
  Object.entries(project.files).forEach(([path, text]) => {
    field(form, `project[files][${path}]`, text);
  });
  document.body.append(form);
  form.submit();
  form.remove();
};
