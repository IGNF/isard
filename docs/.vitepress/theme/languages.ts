/**
 * The language a reader picks in a code group (TypeScript, React, Python, React Native, Web component), kept for the
 * whole site: picked again in every code group of every page that has it, remembered in the browser
 */
import type { Router } from 'vitepress';

const KEY = 'isard-language';

const remembered = (): string | null => {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
};

/** Picks the remembered language in the page's code groups, where they have it */
const pick = () => {
  const language = remembered();

  if (!language) return;
  document.querySelectorAll('.vp-code-group .tabs').forEach((tabs) => {
    const label = [...tabs.querySelectorAll('label')].find((l) => l.textContent?.trim() === language);
    const input = label?.htmlFor ? document.getElementById(label.htmlFor) : null;

    if (label && input instanceof HTMLInputElement && !input.checked) label.click();
  });
};

/** Remembers the language of a code group's tab clicked, and picks it in the pages to come */
export const keepLanguage = (router: Router): void => {
  document.addEventListener('click', (event) => {
    const label = event.target instanceof Element ? event.target.closest('.vp-code-group .tabs label') : null;
    const language = label?.textContent?.trim();

    if (!language || !event.isTrusted) return;
    try {
      localStorage.setItem(KEY, language);
    } catch {
      // Storage refused (a private window): the pick holds for this page only
    }
    requestAnimationFrame(pick);
  });

  const after = router.onAfterRouteChange;

  router.onAfterRouteChange = (to) => {
    after?.(to);
    requestAnimationFrame(pick);
  };
  requestAnimationFrame(pick);
};
