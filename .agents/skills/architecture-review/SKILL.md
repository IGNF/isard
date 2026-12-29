---
name: architecture-review
description: Reviews a proposed isard structure (crates, modules, architecture table or note) before showing or recording it — each notion in a single place, nothing technical in the domain, each name saying its content, each crate of a single kind, no upward dependency or cycle, facts checked in the code, decisions already made respected. Use before presenting or publishing a split, after each change to an architecture table or note (not only at the end), and when the user says a notion appears twice or that "it is mixed" (« c'est mélangé »).
---

# Review of an architecture proposal

To do **after each change**, not once at the end: a local fix (moving a cell, renaming a module) often breaks another
cell, an answer already given or a count. The placement criteria are in the skill `place-the-code`; the decisions
made in `docs/contribute/domain.md` (the code as it is) and `docs/contribute/decisions.md` (the target, each decision with its reasons).

## Procedure

1. **List each notion** of the proposal (one line per cell, per module, per keyword in a description: "time",
   "collisions", "budgets", "sun", "style"…) with **all** the places where it appears.
2. **Run the grid** on this list:

   | Check | Typical gap |
   |---|---|
   | One notion, one single place | "time" in map and in data; "budgets" in streaming and in time |
   | Same word, same meaning | the camera's "collisions" and the labels': rename one |
   | Nothing technical in the domain | SDF rendering, atmosphere pass, draping, particles in a domain crate |
   | Nothing domain in the technique | dates, lon/lat, data formats, MapLibre style in the engine |
   | One crate, a single kind | data types + computations + services in the same crate |
   | Data and processing separate | the tree and its traversal in the same module |
   | The name says the content | `utils`, `core`, `common`, or a name the content has outgrown |
   | Dependencies downward, no cycle | the technique importing the domain for a value |
   | Facts checked in the code | a brick marked ✓ that does not exist (`grep`), an invented tool property |
   | Decisions respected | an answer already given that the change contradicts |
   | Counts and titles up to date | "9 crates" written when there are 8 |

3. **Fix everything that follows** from a fix: the cell, the answers already given that cite it, the titles and
   counts, the workshop note, the board. Then run the grid again.

## Report

The verdict first (ready to show, or not and why in one sentence), then a table `cell → gap → fix`, then the
corrected version. A question the grid does not decide becomes a decision to put (skill `architecture-decision`),
not a silent fix.
