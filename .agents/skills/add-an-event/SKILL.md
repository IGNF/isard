---
name: add-an-event
description: The steps to add an isard event (map.on('…'), a change of a layer's parameter, a loading state) — its type, when to emit it, what it carries, removing the listener. Use when adding a this.emit, a MapEvents key, an event on a layer (« ajouter un événement »), or when an interface must follow a state without polling it.
---

# Add an event

## The steps

In the target, a public event is declared in Rust: an enum with `api(events, host = "…")`, one variant per event.
wasm-facade generates the events interface, `on` and `emit` (`generated-api`). The steps below apply to `main` code
and the web host layer.

1. **Declare it in the events type**, with its doc: for the map, `MapEvents`
   (`crates/domain/map/src/map/api.rs`, `MapEvents`). The doc says when it fires and how often ("at most once per frame").
2. **Emit it after the state is applied**, with the new state read-only:
   ```ts
   this.emit('quality', { quality });   // map.ts, after changing the quality
   ```
3. **Use the typed emitter that exists**: `MapListeners` (`packages/typescript/src/map/events.ts:9`). A listener that
   throws is reported and stops neither the others nor the frame. For a layer, reuse this form rather than writing
   another one (a second one already exists, `Emitter`, in `ui/overlay.ts`: do not multiply them).
4. **`on` returns the function that removes the listener**: `const off = map.on('move', …)`. Every `on` set by a layer
   has its `off` in `whenRemoved` or `stopWith` (`lifecycle`).
5. **Test it**: the action, then the listener received the expected state; after `off`, it receives nothing more.

## Frequency

- One event per state change, not per frame, except those that follow movement (`move`), at most once per frame.
- An event that is costly to prepare is only prepared if it is listened to (like `hoverfeature`, which only picks if
  there is a listener).

## Common mistakes

- Emitting before applying the state: the listener reads the old value.
- Carrying the internal mutable object in the event.
- A listener added by the library without its removal.
