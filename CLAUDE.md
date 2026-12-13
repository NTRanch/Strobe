# Strobe — Claude Code notes

`AGENTS.md` in this repository root is the primary instruction file. Read it first; it covers Strobe's premise and Corruption mechanic, the cast and keeper rulings, the gated Rust engine state, and the build routes. This file adds only Claude-Code-specific notes.

## Claude-specific notes

- The Rust workspace lives under `rust/` (`strobe-core`, `strobe-bridge`, `strobe-game`), not at the repo root — run cargo commands there. The root flake (`nix build`, `nix flake check`, `nix develop`) is the reproducible route; Cargo is the fast dev loop.
- The engine gate is a real artifact: 124 tests passing, clippy/fmt clean, and a golden determinism SHA-256 pinned in tests. After any engine change, re-run the suite and check the golden hash before reporting done; a changed hash needs an explanation, not a quiet re-pin.
- Before summarizing status or planning follow-on work, read `.ai/memory/current.md`, `TRACKER.md`, and `PUBLICATION.md` — publication has its own authorized route (butler, after the Owner's session login) and its own record.
- Do not draft heroine dialogue. The accepted demo copy is scoped to welcome/consent/narration/end-card text; character lines are owed extraction keys.
- There is no `skills/` directory in this repo — conventions live in `AGENTS.md`, `CHARACTERS.md`, and the docs above. Don't go looking for a skill file that isn't there.
