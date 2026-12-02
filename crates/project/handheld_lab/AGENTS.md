# Handheld game tests

Read [README](README.md) for capability semantics, provider selection, build and device validation. The public owner-operated CLI is `devtools`. Its command registration and artifact retrieval live in `game_io.py`, transport in `game_transport.py`, and POSIX device functions and dispatch in `game-probe.sh` and `dispatch.sh`. Keep unsupported providers observable. Linux helpers and their tests live under `helpers/` and `tests/`. Keep private inputs, recordings and built helpers out of the repository.
