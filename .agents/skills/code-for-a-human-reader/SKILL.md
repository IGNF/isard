---
name: code-for-a-human-reader
description: How code in isard is written so that a developer who did not write it can read it — straightforward control flow, plain names, ordinary comments, no private idioms — rather than code that only follows the logic of whoever (or whatever) generated it. Use when writing or reviewing any code, especially generated or ported code, and when someone says the code is hard to follow, "machine code", or reads like it was written for its author (« incompréhensible », « code machine », « on ne sait pas où on va »).
---

# Code for a human reader

At the workshop (November 2026), the iTowns team opened the code and found it hard to follow: it read as if it
answered only the logic of whoever generated it. Code in isard is written for the next developer, who arrives
without the context it was written in.

## The rules

| Instead of | Write |
|---|---|
| a comment that is a chain of noun phrases and possessives (`/** The tiles of the last update's view (z, x, y each), which the next one's holds to */`) | a plain sentence with a subject and a verb: `/** Tiles of the previous view, kept until the new ones are drawn (flat z, x, y). */` |
| a comment on every line, restating it | a comment where the code cannot say why: a constraint, a measured number, a non-obvious order |
| a function of 400 lines that builds closures over a shared `state` object (`vectors()` in `cartography/vectortiles/companions.ts`) | a class whose fields are its state and whose methods are its steps, each a screen at most |
| a mutable value wrapped in an object to keep it `const` (`const pace = { timer: 0 }`, `const once = { done: false }`) | what the code means, so the reader does not decode a trick (this repo prefers `const`; when a value really changes, do not keep the trick silently: write the question in the report, such as "`draping` holds three mutable values: `let`, or fields of a class?", and leave the code as it is until it is answered) |
| a clever one-liner (`flatMap` with a ternary returning `[]`, nested optional chains, a boolean `xor`) | two or three ordinary lines a reader follows at once |
| a name that is a verb alone (`update`, `refresh`, `recut`, `cut`, `ask`, `drop`) on several things | a name that says what and on what: `requestTilesInView`, `recutAllTiles`, `removeTile` |
| a `@internal` field set from outside and called with `?.()` | a dependency given to the constructor (`class-review`) |
| a type or a record defined by position (`style[f + STYLE.fillPattern]`, 32 floats per feature at fixed offsets) | a named structure, or a layout declared once with named fields and read through it |
| a result thrown away to silence the compiler (`let _ = writeln!(out, …)`, `.ok();`, `_ = f()` in TS) | the result handled: `?` in a function that returns it, or the error reported (`report-an-error`); if it truly cannot fail, a function returning `Result` whose doc says why, called once |
| a wall of statements with no blank line, each step glued to the next | a blank line between the steps of a function, around a run of declarations, around `if` and loop blocks, and before `return` (TypeScript, Rust, WGSL); rustfmt and Biome keep the blank lines you write but never add them |
| an abbreviation (`vz`, `vx`, `d`, `r`, `k`, `t`) outside a three-line scope | the word (`sourceZoom`, `levelsPastSource`, `renderer`, `key`, `tile`) |

Renaming a function to follow these rules includes its callers in the same change: that is part of the task, not a
diff overflowing it (`lean-code`). A rule the task cannot apply (a 400-line function turned into a class) goes into
the report as the next step, with the file and the line, rather than being dropped.

## The test

Give the file to someone who has not seen it (a teammate, or an agent with only that file: `fresh-eyes`) and ask
what it does and where its data goes next. If they need the author's explanation, rewrite until they don't.

A check you can run alone: reread a rewritten comment against the old one, fact by fact. Every unit, number and case
the old one said (fill, line, background) is still there; a clearer comment that lost a fact is wrong. For a
whole path through the code, `trace-a-path`.

## Red flags

- A reader has to keep more than three things in mind to follow a function.
- The comments read as a different language from the code around them.
- A reviewer asks "why?" and the answer is "because the generator did it that way".
