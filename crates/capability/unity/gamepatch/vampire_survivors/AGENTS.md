# Vampire Survivors gamepatch

> Opt-in fallback for one missing debug shader: when `Shader.Find("Hidden/Internal-Colored")` returns null, retry once with `Sprites/Default`.
> Opt-in preloader probe: bounded managed-stack and boot-chain observation for a Title whose first scene never leaves its loading screen.

## Role
Capability `vampire_survivors`, kind `gamepatch`, package gate `com.poncle.vampiresurvivors`, requires `unity_6,il2cpp_patch`. Optional, off by default and not deployed for Silksong.

## Design
- Init (ABI -2) arms only when the package matches and `game_patches.vampire_survivors.missing_debug_shader` is true. It then subscribes to `Il2cpp` and `Il2cppReady` (one install attempt); -3 on rejection.
- Install (aarch64 Linux only): bind IL2CPP exports through the shared `rudroid_unity_common::il2cpp::Il2cpp`, require the pointer-width GC-handle ABI for the exact Unity build, verify the `Shader.Find` signature, then redirect it with `arm64_detour::install_quiescent`. The typed `Original::install_quiescent` checks the C-unwind replacement/slot types and publishes the trampoline in the same idle window.
- The `extern "C-unwind"` hook calls the original first. Only a null result for exactly `Hidden/Internal-Colored` retries with a GC-rooted `Sprites/Default`, freed by a guard even on unwind. Log tag `VS_GAMEPATCH`.
- `game_patches.vampire_survivors.trace_preloader` additionally installs `probe.rs` after the shader detour. It only reads: coroutine inventory and boot-chain `MoveNext` counters, stage hooks that report the Title's own load progress, and on-request dumps (`/tmp/vs_stack`, `/tmp/vs_meta`, `/tmp/vs_cls`, `/tmp/vs_btns`, `/tmp/vs_press`). Every dump is a non-creating lookup; a request file is consumed once. Bundle readability checks open the file, read the header and close it, so the Title's own `AssetBundle.LoadFromFile` stays the only loader of a bundle.
- `sampler.rs` stays off unless `VS_SAMPLER=1`: it walks every IL2CPP class/method to build a name table and then stop-the-world samples the main thread 512 times, which costs seconds inside the preloader window. The probe is diagnostic-only and never changes guest state.

## Constraints
- Stay opt-in and Title-gated; never modify the APK, metadata or any successful lookup.
- Never load a bundle for validation: a second `AssetBundle.LoadFromFile` of the same path makes Addressables return null inside `WaitForCompletion`, and the resulting `InvalidOperationException` aborts the Title's start coroutine.
- Pair every GC handle with a free, never make guest pointers Rust owners, add no C code, and hold no Rust lock between the two lookups.
- Guest exceptions cross the hook only through `C-unwind`, never a plain C ABI.
- Builds outside unity-common's exact-build table (currently 6000.0.61f1/ARM64) keep the original entry.
- Title adaptation only; it does not explain missing builtin shaders under Docker Mesa.

## Contents

| Name | Path | Responsibility |
|------|------|----------------|
| Manifest | `Cargo.toml` | `cdylib` + `rlib` `vampire_survivors`; depends on common and unity-common |
| Patch | `src/lib.rs` | Descriptor, enable check, ABI checks, quiescent detour, fallback lookup |
| Preloader probe | `src/probe.rs` | Coroutine/boot-chain counters, stage progress, on-request stack/class/button dumps, bundle readability check |
| Stack sampler | `src/sampler.rs` | `VS_SAMPLER=1`-gated IL2CPP name table and bounded main-thread sampling |
| Unit tests | `tests/unit/` | Exact-name gating, failure preservation, unwind release, enable rules |
