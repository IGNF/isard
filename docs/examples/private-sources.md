# Private sources

Sign in with a Géoplateforme account: the map shows a private stream, the communes of the Métropole Nice Côte d'Azur
colored by their forest.

What happens, step by step:

1. **The account.** Its login and password make an `Authorization` header (Basic: `login:password` in base64). The
   Géoplateforme lets a page of another origin send this header (CORS), not `apikey`.
2. **The check.** The stream's metadata is asked once with the header: the Géoplateforme says whether the account
   is known (401 otherwise) and whether it may read the stream (403 otherwise).
3. **The header everywhere.** `setRequestHeaders('https://data.geopf.fr/private/', { Authorization })`: every request
   isard makes to a URL starting with the prefix carries it, from the page, its workers and its engine. Here the
   vector tiles, asked by the workers.
4. **The communes.** A MapLibre style whose source is the private stream's tiles, drawn by `vectorTiles()`.
5. **Signing out.** `setRequestHeaders(prefix)` without headers stops it, and the communes are removed.

A server behind single sign-on works the same way, its token in place of the account: `Authorization: Bearer …`,
called again with the renewed token. See [Private sources](../guide/geoplateforme#private-sources).

The communes are a beta of the IGN: only the accounts given access to them see them. The account goes to the
Géoplateforme only.

<LiveExample slug="private-sources" react height="520px" />

<ExampleCalls slug="private-sources" />

::: code-group

<<< @/../examples/private-sources/main.ts [TypeScript]

<<< @/../examples/react/private-sources/main.tsx [React]

<<< @/../examples/python/private-sources.py [Python]

<<< @/../examples/react-native/private-sources/main.tsx [React Native]

<<< @/../examples/shared/private-sources.ts [shared/private-sources.ts]

<<< @/../examples/element/private-sources/index.html [Web component]

<<< @/../examples/element/private-sources/main.ts [Web component (script)]

:::
