# On a closed network

Defence and civil security applications run on closed networks: nothing may be fetched outside the origins the
application allows, and the code is audited before it is deployed. isard runs there once two things are done: its
requests kept on the network's origins, and the files it takes from third-party hosts by default served from the
network instead.

## The requests kept on the allowed origins

```ts
import { setAllowedOrigins } from "isard";

setAllowedOrigins(["https://tiles.example.mil", "https://maps.example.mil"], {
  onRefused: (url) => console.error(`refused: ${url}`), // by default a warning, once per origin
});
```

For the whole page, as `setRequestHeaders`: every map, the ones to come, their workers and their engines. A request
elsewhere is refused before it goes out and reported; its tile or layer is left empty, and it is not asked again.
The page's origin is always allowed, `data:` and `blob:` URLs too. Without origins, any is allowed again.

What isard fetches from third-party hosts unless told otherwise, and so refuses on a closed network until it is served
from the network:

| What                                                                                 | From                                 | Option                                                         |
| ------------------------------------------------------------------------------------ | ------------------------------------ | -------------------------------------------------------------- |
| The vector basemaps' styles, sprites and fonts (`osm-*`, `ign-plan*`)                | tiles.openfreemap.org, data.geopf.fr | `basemap: 'none'`, then `map.vectorTiles({ style })`           |
| Their vector tiles                                                                   | tiles.openfreemap.org, data.geopf.fr | the style's `sources`                                          |
| The labels' fonts of the symbol layers                                               | tiles.openfreemap.org                | `glyphs`                                                       |
| web-ifc (IFC models)                                                                | cdn.jsdelivr.net                     | `webIfc`                                                       |
| The relief (`terrain: true`)                                                         | s3.amazonaws.com                     | `terrain: { url, encoding }`                                   |
| The relief of the Moon and Mars (`terrain: true`)                                    | trek.nasa.gov                        | `terrain: { url }`                                             |
| Panoramax's photos (the `panoramax…` functions)                                      | panoramax.ign.fr                     | their `api`                                                    |
| The IGN's Bâtiments 3D (`batiments3d()`)                                             | prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net | its `url`                                                  |
| The Géoplateforme's services (`ign-*` basemaps, the `isard/geoplateforme` functions) | data.geopf.fr                        | the network's own copies, given as a raster's `url` or a style |

isard's own files (its engines, modules and workers, the Draco and KTX2 decoders among them) are served next to its
module, from the application.

## The files gathered: `isard assets`

Where the internet is reachable, `isard assets` gathers web-ifc, the fonts and the styles into a folder,
to copy to the network's server; it prints what to give the map. It is a command of isard's command line
([preparing data](./prepare)), which the npm package `isard` runs without Rust (its binary for macOS, Linux with glibc
or Windows, installed with it); from a clone of the repository, `cargo install --path apps/tools` puts it on the PATH
as `isard`:

```sh
npx isard assets isard-assets/ --base https://maps.example.mil/isard-assets/
#   --only ifc,fonts,styles            a part of them (default all)
#   --last-code 0x24f                  the fonts' first ranges only (Latin); default the first 65,536 characters
```

| Folder                                  | What                                                                                                                                                       |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `web-ifc/`                              | `web-ifc-api.js` and its WebAssembly                                                                                                                       |
| `fonts/<font>/<range>.pbf`              | the fonts of the labels (Noto Sans) and of the styles (Source Sans Pro for PLAN IGN)                                                                       |
| `styles/<name>.json`, `sprites/<name>/` | OpenFreeMap's styles (`positron`, `liberty`, `bright`, `dark`, `fiord`) and PLAN IGN's (`standard`, `grey`), their fonts and sprites taken from the folder |

The styles' `sources` are left as they are: point them to the network's tile server (its vector tiles in the same
schema: OpenMapTiles for OpenFreeMap's styles, the PLAN IGN's for its own), or serve the tiles as one PMTiles archive.

```ts
const ASSETS = "https://maps.example.mil/isard-assets/";

setAllowedOrigins(["https://maps.example.mil", "https://tiles.example.mil"]);

const map = await GeoMap.create(element, {
  basemap: "none",
  glyphs: `${ASSETS}fonts/{fontstack}/{range}.pbf`,
  terrain: {
    url: "https://tiles.example.mil/relief/{z}/{x}/{y}.png",
    encoding: "terrarium",
  },
});
const plan = map.vectorTiles({ style: `${ASSETS}styles/standard.json` });

plan.vectors();
plan.labels();

map.addModels({ url: "building.ifc", format: "ifc", webIfc: `${ASSETS}web-ifc/` });
```

A server serves the fonts' folders by their names, spaces included (`Noto%20Sans%20Regular/0-255.pbf`), with the
`Access-Control-Allow-Origin` header when it is not the page's origin.

The example [A closed network](../examples/closed-network) does this, in its four versions.

## The browser's own lock

A Content Security Policy keeps the rest of the page on the network too, isard's allowed origins its `connect-src`.
isard needs no `'unsafe-eval'` nor `'unsafe-inline'`:

```
Content-Security-Policy: default-src 'self'; connect-src 'self' https://maps.example.mil https://tiles.example.mil;
  img-src 'self' blob: data:; worker-src 'self' blob:; script-src 'self' 'wasm-unsafe-eval' blob:;
  style-src 'self'; font-src 'self'
```

- `'wasm-unsafe-eval'`: its engines and modules are WebAssembly.
- `blob:` workers: web-ifc runs in a worker of a `blob:` URL (`worker-src blob:`, its script `script-src blob:`).
- `blob:` and `data:` images: the images isard decodes and makes in the page.

The example _A closed network_ sets this policy (in a `<meta>`), and the visual tests fail it on anything the policy
refuses, or on any request to another origin than the ones it allows: checked on every pull request.

## The audit

- **No telemetry**: isard sends nothing anywhere but the requests of its layers, basemaps and decoders, each one of the
  table above, all of them kept on the allowed origins.
- **A bill of materials**: each GitHub release has its `isard-<version>.cdx.json` (CycloneDX 1.5). The npm package
  has no dependency of its own, React and three.js being the application's (its peers); it lists
  the crates `isard`'s WebAssembly modules are built from, each with the modules it is in and its licence, and the
  Python package's dependencies from PyPI. `bun scripts/build/sbom.ts` makes it from the repository.
- **The crates checked**: `cargo deny` on every pull request (known vulnerabilities, licences, sources: `deny.toml`).
