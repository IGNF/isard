/**
 * Private sources: a private stream of the Géoplateforme read with an account. Once signed in, its `Authorization`
 * header goes with every request isard makes to the private streams (`setRequestHeaders`: from the page, its workers
 * and its engine), and the communes of the Métropole Nice Côte d'Azur come as vector tiles, colored by their forest;
 * signed out, the header stops and the communes go.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { setRequestHeaders, type VectorTiles } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';
import { basic, CENTER, COMMUNES_STYLE, PRIVATE, refused, SIGNED_IN } from '../../shared/private-sources.ts';

const view = mapElement();

view.options = {
  center: CENTER,
};
defineIsardMap();

const map = await view.ready;
const form = element('account', HTMLFormElement);
const login = element('login', HTMLInputElement);
const password = element('password', HTMLInputElement);
const button = element('sign', HTMLButtonElement);
const status = element('status');
// The communes while signed in
const shown: { tiles?: VectorTiles | undefined } = {};

const signOut = () => {
  setRequestHeaders(PRIVATE);
  shown.tiles?.remove();
  shown.tiles = undefined;
  button.textContent = 'Sign in';
  status.textContent = '';
};

const signIn = async () => {
  const authorization = basic(login.value, password.value);

  status.textContent = 'Signing in…';

  const why = await refused(authorization);

  if (why) {
    status.textContent = why;

    return;
  }
  setRequestHeaders(PRIVATE, { Authorization: authorization });
  shown.tiles = map.vectorTiles({ style: COMMUNES_STYLE, attribution: 'Métropole Nice Côte d’Azur, IGN (beta)' });
  shown.tiles.vectors();
  button.textContent = 'Sign out';
  status.textContent = SIGNED_IN;
};

form.addEventListener('submit', (event) => {
  event.preventDefault();
  if (shown.tiles) signOut();
  else
    signIn().catch((error: unknown) => {
      status.textContent = String(error);
    });
});
