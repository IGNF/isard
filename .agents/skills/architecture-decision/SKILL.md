---
name: architecture-decision
description: Puts an isard architecture question to the team so it can decide (workshop, meeting, whiteboard, issue), then records the decision and carries it to every place where it matters. Use when a structural point is still open, before listing questions for a workshop or a meeting (« atelier », « réunion »), when a notion has no obvious place, and when the user finds questions "too technical" (« trop techniques ») or does not see what to do with them.
---

# Putting an architecture decision

A workshop question is read by developers, a project manager, a geodesist: it says **what is being decided** and
**what it changes**, not an implementation detail.

## The shape of a question

Each question has these parts, in this order:

1. **The decision**, in one plain-language sentence, without a crate or library name if it can be avoided:
   "Who decides the order of the work at each frame?", not "frame loop owner: engine or map?".
2. **The options** (A, B, rarely C), each on one line, with what it concretely implies.
3. **The stakes**: what the choice changes for fluidity, maintenance over ten years, the trades' autonomy, size,
   development time (the repo's principles: `CONTRIBUTING.md`, `docs/architecture.md`).
4. **The proposal**, and why in one sentence.
5. **What decides** if the workshop cannot: the measurement (which one, against what), who does it, by when.

Before writing the options: **check every fact** they put forward (in the code with `grep`, in the tool's docs); an
option based on a false property skews the decision. Group the questions that are about the same thing (two naming
questions → one). Order: first what blocks the rest or starts soon, names at the end.

## After the decision

1. Mark it decided (✓) with its answer, where the question is asked (board, note).
2. Carry it to where it matters: `docs/contribute/decisions.md` (the decision and its reasons, in the section it
   belongs to; a point not yet confirmed stays on the board), then `docs/contribute/domain.md` or `docs/architecture.md`
   when it changes the code's rules or how the parts talk.
3. Run the review again (skill `architecture-review`) on everything the decision touches: a decision often
   contradicts a cell or an answer written before it.
4. A decision that stays open keeps its proposal visible (in grey on a board) so everyone can answer it; reread it
   before any new change.
