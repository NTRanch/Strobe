# Strobe — agent instructions

Strobe is an adult game from Nice Thoughts Ranch: *ten women, ten hidden desires, one phone that knows.* A strobe light catches what continuous light hides — each heroine is living a double life, a performance (the good girlfriend, the competent professional) over a specific desire she has always had. The player's job is not to change her; it is to be the one she is finally honest with. Going deeper is always her idea as much as yours: nobody is broken in this game, and nobody is ruined.

Each arc follows one heroine through six stages — from *Unaware*, through the first spark and secret practice, to the flip where she stops hiding and starts choosing. Progress is measured in **Corruption**: her growing appetite for her own kink. It rises only when play matches what she actually wants; rush her or play off her desire and it cools. There is no way to install a desire she doesn't have.

## Cast and content of record

- `CHARACTERS.md` — the cast of record: Vivienne, Kaisa, Valentina, Maren, Yuna, Katya, Manon, Zuzana, Cordelia, Sadie.
- The full storefront page lives at `docs/GAME-PAGE.md`; `docs/cast/` carries per-character material.
- `stories/`, `game/`, and `portraits/` carry the narrative, game content, and portrait assets.
- Vivienne's keeper pair is RULED (2026-10-28): Begin = C1 cel, End = E2 magenta gown (E1 black lace is the alternate). The demo's C1 portrait is the keeper Begin.
- Player-facing copy: the agent-drafted demo copy (welcome, consent, narration, end card) was ACCEPTED for the demo (2026-11-06). No character dialogue was invented — her lines remain owed keys, extracted from the prompt cards, not authored ad hoc.

## Engine and current state

- Engine: Bevy / Rust (Owner ruling 2026-10-25). The Rust game is COMPLETE and gated: workspace `strobe-core` + `strobe-bridge` + `strobe-game` (Bevy 0.20 subcrates) under `rust/`, 124 passed / 0 failed, clippy and fmt clean, with a golden determinism SHA-256 pinned in tests and reproduced from fresh state twice (re-gated 2026-11-05 on the final tree). Do not break that gate casually — if tests or the golden hash move, say why.
- Demo: the windowed `strobe-play` demo covers the full first chapter (guided consent + practice → first real session → first banked clear → Stage 1 "Curious" + Feed unlock → end card; free play continues). Linux and Windows demo zips are byte-identical to the gated build. The demo ships SILENT — no audio assets have landed yet.
- Publication state is tracked in `PUBLICATION.md` and `TRACKER.md`; the itch demo upload was authorized 2026-11-06 and runs through butler once the Owner completes `butler login` (session-only credential posture). Do not invent a different upload route or credential handling.
- `.ai/memory/current.md` (2026-11-06) is the current-state snapshot; read it before reporting status.

## Build

The `rust/` workspace is the fast dev loop with Cargo. The repo root carries a Nix flake for reproducible builds:

- `nix build` — sandboxed package build (crane; no network at build time, all inputs pinned in `flake.lock`).
- `nix flake check` — the package build; its check phase runs the test suite where `doCheck` is set.
- `nix develop` — dev shell with the pinned toolchain and native inputs.

Estate pins: nixpkgs and crane are pinned to the same revisions across the estate (proven by phlow's flake.lock, 2026-12-02), so builds are comparable repo to repo.

## Other structure

- `book/` + `book.toml` — mdBook documentation.
- `code-intel/` — SCIP index material.
- `docs/` — `GAME-PAGE.md`, `PHORGE-PLAN.md`, `cast/`, and the hero cast image.

## Working rules

- Consent and agency are mechanics, not flavor: any change to stage progression, Corruption, or session flow must preserve the rule that progress only follows play matching her actual desire, and that deeper steps are her choice.
- Character voice is extraction, not invention: do not write dialogue for a heroine where the record says her lines are owed keys.
- Keeper art is ruled, not re-rolled: Vivienne's Begin/End pair above is settled; follow-on work (her expression set, 12-frame animated idle) builds on the keepers.
- Keep the demo honest: it ships silent until audio assets actually land, and packaged builds must stay byte-identical to the gated build they claim to be.
