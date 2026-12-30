# isard's widgets

The buttons, the scale bar, the search box, the coordinates, the minimap, the time slider, the markers, the popups and
the panels around isard's map. Delivered in the `isard` npm package as `isard/ui`, their React components as
`isard/ui/react`; this folder is not a package of its own.

- `src/` imports `isard` by its name, as an application does, never a file of `packages/typescript`
  (`scripts/lint/widgets.ts`, in `bun run lint`). What a widget lacks is made public there first.
- What a widget computes (the scale's round length, the coordinates' text, the minimap's view) is in Rust,
  `crates/domain/widgets`.
- `src/style-sheet.ts` holds their styles, the map's own being `packages/typescript/src/map/style-sheet.ts`.
- A control by its type, as a map's description names it: `src/described.ts`.

`bun test packages/ui` runs their tests, `bun run build` puts them in `packages/typescript/dist/ui`.
