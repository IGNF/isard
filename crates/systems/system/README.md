# isard-system

> **What isard asks of the outside world, and how the browser and a native application give it.** The other crates call
> its ports and never know where they run; only here do `web_sys`, `js_sys` and the network appear.

```sh
cargo test -p isard-system --features native
```

| Module | |
|---|---|
| `ports` | the traits: `Fetch` (a GET of a URL, its priority and its timeouts; its body where the platform holds it (the browser's `Uint8Array`, a `Vec` natively), `None` for 204, 404, 410, or a `FetchError`: an error status, no answer, timed out, refused by the page's rules; cancelled by the caller's `AbortSignal` in the browser or by dropping its future) and `Clock` (a wait); `Answer`, a whole answer for the former engine's native network port |
| `web` (feature `web`) | `Browser`: the page's or the worker's `fetch` and `setTimeout`, a request aborted by its caller's signal, past its timeout (the controller's own `abort`, bound: no Rust closure left with the browser) or when its future is dropped; `rules`: the page's request headers by URL prefix and its check of the allowed origins, as each WebAssembly module that downloads receives them (the engine's, the vector tiles') |
| `native` (feature `native`) | `Network`: HTTPS on the calling thread (ureq: rustls, gzip, `https_proxy`), its user agent the application's, with a cache on disk standing for the browser's HTTP cache; `Thread`: the thread's own sleep; `block_on` |
| `url` | a URL resolved against the document holding it (a tileset's content, a Virtual Point Cloud's files, an OGC API's links), the former core's and the services' alike |
| (the crate) | `fnv1a`: the name of a cached answer's file, a blank tile's fingerprint (the former engine's too) |

Who uses it: `isard-layers::vector_tiles::download` (a vector tile's bytes, its timeouts and retries) through the
vector tiles module (`bindings/vector-tiles`, `web`) and the native application (`apps/native`, `native`); the former
engine reads the page's request rules from `web::rules`.

The other ports decided in [the target architecture](../../../docs/contribute/target.md) (`Tasks`, `ImageDecode`,
`Cache`) come with their first user, as do the range requests (point clouds) and `reload` (past the HTTP cache) that
the former engine's network still makes itself.
