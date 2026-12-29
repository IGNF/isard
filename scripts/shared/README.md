# Shared

What the scripts share, imported, never run on its own:

- `args.ts`: names, flags (`--headed`) and options (`--size=1280x800`) read the same way by every script.
- `server.ts`: the repository's files served on 127.0.0.1 on a free port, paths kept inside the folders served.
- `chrome.ts`: the Chrome the scripts drive (the visual tests' pinned headless shell, or the installed one), its
  flags (ANGLE's backend, the proxy), isard from jsDelivr answered by the local build.
- `measure-lock.ts`: the lock every measuring script takes, so that two never measure at once.
- `stats.ts`: percentiles, medians, frame intervals, sizes and durations as the measuring scripts print them.
