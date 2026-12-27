# Time Will Bill

> Picking up the work? Start with `HANDOFF.md` in the private repo `forkcommons/time-and-billing-notes`. This branch (`rebuild`) is the new program; branch `main` is the old one.

Time tracking and billing that you run yourself. **Being built again; do not use yet.**

## Stack
| Part | Choice | Why |
|---|---|---|
| Core | Rust (axum, rusqlite) | One program file, fast, few faults at run time |
| Screens | TypeScript, React | Used in a browser, packed in the program |
| Data | SQLite | One file; easy to back up; no database server |
| Phone and desktop apps | Tauri | Same screens and same core |

Chosen by Scott Converse, Dec 25 2026. How it is built: [ARCHITECTURE.md](ARCHITECTURE.md).

## Licence
GPL-3.0. Time Will Bill does what TimeTracker (GPL-3.0) does; that program was the guide for its functions.
