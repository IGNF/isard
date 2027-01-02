# isard-system

> **What isard asks of the outside world, and how the browser and a native application give it.** The other crates call
> its ports and never know where they run; only here does the network appear, and `web_sys` and
> `js_sys` too but for two places: `isard-rhi`'s images made from the browser's own (`memory`), and the bindings.

```sh
cargo test -p isard-system --features native
```

| Module | |
|---|---|
| `ports::fetch` | `Fetch`: a GET of a URL, its priority and its timeouts, cancelled by the caller's `AbortSignal` in the browser or by dropping its future. Its body stays where the platform holds it (the browser's `Uint8Array`, a `Vec` natively); `None` for 204, 404 and 410, else a `FetchError`. `Answer`: a whole answer, its status not sorted (`native::local::LocalNetwork`'s) |
| `ports::clock` | `Clock`: the monotonic time in milliseconds, a wait |
| `ports::tasks` | `Tasks`: work run away from the frame's thread, input bytes giving output bytes, with an affinity key and a state shared by `broadcast`. `HostedTasks`: the host of one kind of task of a map (the 3D Tiles contents, the point clouds) and the results their layers have not taken yet |
| `ports::image_decode` | `ImageDecode`: an encoded image decoded at a `DecodeSize` (its own, a square, a square to the nearest pixel for colors read as data, a given width and height) into the platform's image, a square's edges read too when a blank-tile rule asks |
| `web` (feature `web`) | `Browser`: the page's or the worker's `fetch`, `setTimeout` and `performance.now()`, `console`: its warnings and errors, a request aborted by its caller's signal, past its timeout (the controller's own `abort`, bound: no Rust closure left with the browser) or when its future is dropped; `rules`: the page's request headers by URL prefix and its check of the allowed origins, as each WebAssembly module that downloads receives them (the engine's, the vector tiles'); `images`: `ImageDecode` on the browser's `createImageBitmap` at the size, or the page's decoding workers when the edges are asked |
| `web::values` | The page's values as an export reads them (a field, a number, a time, an array, typed arrays) and the plain objects it gives back: an error is answered, never thrown under a borrowed object; `clippy.toml` sends people here |
| `web::failures` | A failed request as it goes from a worker to the page: an `Error` with an `askAgain` property (`never`, `refused`, `slower`, `later`), so the module that asked follows the one retry rule |
| `native` (feature `native`) | `Network`: HTTPS on the calling thread (ureq: rustls, gzip, `https_proxy`), its user agent the application's, with an HTTP cache as the browser's (RFC 9111): `native::cache_rules` decides from an answer's headers whether it is kept, how long it is given again and what the server is asked after that; `native::cache` keeps it, `DiskCache` in a folder (1 GB) or `MemoryCache` without one (64 MB), the least recently used let go first; `native::revalidations` asks again for the stale answers given, on threads that end with the last clone of the `Network`; `Network::with_cache` takes the application's own `Cache`, a `DiskCache` of another budget, or none; `Thread`: the thread's own sleep; `block_on`; `native::local`: what a thread that never waits asks (the application's, which draws): its tasks (`spawn`, run by `run_tasks` in the event loop), its clock (`Local`, a wait that leaves the thread free), its network answering later (`LocalNetwork`, a request given up by its `Abort`; `LocalFetch`: it as the `Fetch` port); `native::console`: the standard error; `native::threads::Threads`: `Tasks` on a few threads (those of `High` priority first, the shared state read once per version); `native::images::Images`: `ImageDecode` on a few threads with the `image` crate (JPEG, PNG), waking the application's loop when a decode is done, an image aborted by dropping its future, a decoder's panic answered as an error |
| `ports::video_decode` and `native::video` | `VideoDecode`: a video's frame at a time the caller gives (the map's clock drives the video, as Cesium's `VideoSynchronizer`), RGBA pixels with the frame's own time, None while the frame shown is still the one; `native::video::open`: a video file through AVFoundation on Apple's systems (`AVAssetReader`, a new reader when the time goes back or far ahead), `VideoError::Unavailable` on the other systems until they have a decoder (GStreamer or FFmpeg, Media Foundation). The page's `<video>` element plays on its own clock and is not behind this port |
| `ports::cache` | `Cache`: bytes kept by key for the native network, which says when they may be given again; a cache only stores them and chooses what to let go |
| (the crate) `IntoBytes` | a body read as bytes, whatever holds it (`Vec<u8>` natively, the browser's `Uint8Array`), so that a caller reads an answer without knowing its platform |
| `retry` | `Retried`: the requests of any `Fetch` asked again, after a pause on a `Clock`, when they fail for a reason that may pass (no answer, 429, the server's own failure), for a file nothing asks for again later (a style's sprites natively) |
| `url` | a URL resolved against the document holding it (a tileset's content, a Virtual Point Cloud's files, an OGC API's links), the layers' and the services' alike |
| (the crate) | `fnv1a`: the name of a cached answer's file, a blank tile's fingerprint |

Who uses it: `isard-layers::xyz::download` (a tile's bytes, its timeouts and retries) through the vector tiles module
(`bindings/vector-tiles`, `web`), and `isard-layers::xyz::archive` (tiles read from a `PMTiles` or `MBTiles` file by
range requests) through the archives module (`bindings/archives`) and the native application (`apps/native`, `native`);
the engine reads the page's request rules from `web::rules`. `Tasks`: `isard-layers::vector_tiles` (the task, `task`, and
the style it reads, `layer::TaskStyle`), run natively by `Threads` (`apps/native`) and handed to the engine as a
`Box<dyn Tasks>`; on the web the page's task workers run each task (`WebTasks`, given its host by the page's
`setTasks`), their results put in an inbox by the callback each task is started with and taken by `finished`, as from
the threads. `ImageDecode`: the engine's raster tiles and, natively, the 3D Tiles' and models' textures.

Natively the network's cache is a port (`ports::cache::Cache`), on disk or in memory unless the application gives its own;
in a browser the HTTP cache is the browser's. `Request.reload` asks past the HTTP cache. Range requests are here: `Request.range` asks for those bytes of the
body only (a tile archive read in place; a server that ignores ranges answers with the whole body, which the caller
cuts), and `web::FetchPriority` is the browser's Fetch Priority handed to its `fetch`.
