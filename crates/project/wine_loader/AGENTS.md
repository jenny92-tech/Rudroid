# Je-Wine

## Role

Je-Wine runs Windows programs through Box64 and Wine in per-game Linux namespaces. Launcher Pack supplies the menu, game adapters, SD-card installer and entry scripts.

## Design

The device selects an environment. The environment resolves the game’s requested API against the component catalog. The session retains its own Wine prefix, input mapping and presentation token through teardown. Device/firmware matching and host prerequisite checks precede installation.

## Constraints

Preserve the Je-Wine shell, bottle, environment and save contracts. Never package a used image or prefix. Verified registration remains LoongOS 1.4.0.36 / MiniLoong. `rg-vita-pro-anbernic` is experimental (ANBERNIC V1.0.1 / RK3576): pathway smoked, gameplay not verified; Ports entry is card-root `ports/` → `roms/windows`, not system Wine. Retain [the original license](LICENSE) and the upstream provenance and notices.

## Contents

| Location | Responsibility |
|---|---|
| `src/wine_session.py`, `run.sh`, `wine_input.py` in src | Isolated sessions, runtime bring-up, input ownership |
| `src/wine_catalog.py`, `src/{devices,environments,components}/` | Device matching, provider selection, component checksums |
| `src/runtime_{install,mount}.py`, `src/wine_{package,layout}.py` | Component import, atomic install, mount identity and portable layout |
| `src/wine_{bottle,game}.py`, `src/preprocessors/` | Title schema, offline resource preparation |
| `src/scripts/`, `src/runtime-patches/`, `src/wine_*.c` | Component builders and pinned native patches/helpers |
| [Build and migration](README.md), `tests/` | Independent build inputs, provenance and regression scope |
