---
name: lean-code
description: The typical flaws of generated code, to remove before handing in an isard change — abstractions without a second use, options nobody asked for, dead code, TODOs, functions too long, comments that paraphrase, a diff that overflows the task, a style different from the surrounding code. Use before handing in or committing any code written by an agent, when reviewing a generated diff, and when a change looks bigger than the request.
---

# Lean code

Code is judged on what it will cost to maintain for ten years, not on its completeness. Before handing in a change,
remove what follows.

## What to remove

| Flaw | What to have instead |
|---|---|
| an interface, a trait or a factory with a single implementation | the concrete type; an interface exists only for a decided boundary (a systems port, a backend of the RHI) or a real second use |
| an option, a parameter or a case the request does not have | nothing; it will be added when someone needs it |
| dead code, commented out, or "kept just in case" | deleted; git keeps it |
| `TODO`, `FIXME`, temporary workaround | done now, or an issue; nothing in the code |
| a function that does several things (more than one screen, several levels of abstraction) | one function per step, each named by what it does |
| a comment that paraphrases the code ("increments the counter") | deleted; a comment says the why, the unit, the number |
| a `catch` that swallows | `report-an-error` |
| a diff that touches files outside the task (reformatting, renames along the way) | another PR, or nothing |
| a style different from the surrounding code (loops where the file uses array methods, `let` where it has `const`) | the file's style; the repo's convention wins over habit |
| an `as` or an `unwrap()` to silence the compiler | a type guard, a handled `Result` |
| a defensive check (`?? []`, `if (!x) return`, `try` around code that cannot fail) on a value the type guarantees | nothing: trust the type; check only at the boundaries (network, file, worker message, user input) |
| a re-export (`export { x } from …`) to keep an old path, or a deprecated alias | the callers updated in the same change; no shim |
| a behaviour next to the request changed to make it "consistent" (a cap, a reset, a default) | unchanged; say in the report what it would take, and let the requester decide |
| an options object, or an exported options type, for a single new parameter | a plain parameter with its default; an object once there are two |
| a test that waits real time (a `setTimeout` of a second in a test) | the clock replaced at the boundary (`write-a-unit-test`) |
| a mock of the code's inside (an isard function, class) in a test | a mock only at the boundaries (network, clock, GPU); the inside is tested for real |

## The final check

Reread the whole diff, line by line, asking for each line: "does the request require it?". What does not pass this
question leaves the diff. Then list, in the report, every behaviour the diff changes besides the one asked; each one
needs the requester's yes.

## Warning signs

- The diff is twice as long as the request suggested.
- A word like `generic`, `flexible`, `extensible` or `future` in a comment or a name.
- A new `utils`, `helpers` or `common` file.
