---
name: add-a-budget-constant
description: The steps to add or change a budget or fine-tuning constant in isard (delay in ms, memory in MB, number of tiles, threads, requests) — its name, its doc with the measurement that justifies it, its single place, when it depends on quality, the before/after measurement. Use when writing or changing a constant such as UPLOAD_MS, VECTOR_MOVE_REFRESH_MS, PARKED_TILES, CACHE_MB, THREADS, or a QualitySettings field (« ajouter une constante de budget »).
---

# Add a budget constant

## The steps

1. **The name carries the unit**: `UPLOAD_MS`, `CACHE_MB`, `PARKED_TILES`, `MOVE_REFRESH_MS`. In UPPERCASE, in English.
2. **The doc says what it bounds and why this value**, with the measured figure when there is one:
   ```rust
   /// Threads making the engine's requests … 24, as many as a raster layer asks at once: after a fast flight over the
   /// orthophotos on the globe, everything in view loads in 1.1 to 1.3 s, 1.3 to 2.0 s with 8
   const THREADS: usize = 24;
   ```
   (`apps/native/src/app/network.rs`)
3. **A single place, close to its only user.** If two languages need it (TS and Rust, web and native), it lives in
   Rust, and the TS receives it (export, or value declared and generated). Two copies are two values that end up
   diverging. Fixed example: `OVERZOOM_LEVEL`, once in
   `crates/domain/layers/src/vector_tiles/source.rs` (it was in the TS and in the native app). To fix:
   `VECTOR_MOVE_REFRESH_MS` (TS) and `MOVE_REFRESH_MS` (native).
4. **If it depends on the device or on quality**, it is not a constant: it is a field of `QualitySettings`
   (`crates/technique/graphic-engine/src/streaming/quality.rs`, for example `cached_megabytes`), with its value per quality.
5. **Changing its value is a performance change**: measure before and after against main (`perf-measure`), and the new
   figure replaces the old one in the doc.

## Common mistakes

- A magic number in the code (`setTimeout(…, 250)`) without a named constant.
- A constant copied into a second file "to avoid an import".
- A doc that only says what the name says ("The upload time"), with no why and no figure.
