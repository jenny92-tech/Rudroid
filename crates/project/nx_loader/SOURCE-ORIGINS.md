# Source origins

Original Linux publication: [jenny92-tech/nx-linux](https://github.com/jenny92-tech/nx-linux). This publication adds the separate Soul Knight NS adapter while retaining upstream source attribution and title-specific validation boundaries.

This Linux fork is based on d2r-mobile. The local source baseline is commit `3cfb9e806e1ba45428e816b84112cf099f900f8b`, obtained from `dodola/d2r-mobile`; the original upstream is `jhaizhou-ops/d2r-mobile`. Linux service, resource preparation and shared graphics changes are maintained in this fork.

The existing MIT license and code attribution are preserved. Third-party source files retain their own terms; the root license does not replace them.

| Component | Local source or notice |
|---|---|
| Original project | `LICENSE`, original source headers |
| Ryujinx shader translation | `dm/third_party/ryujinx/README.md`, `dm/third_party/ryujinx/LICENSE.txt` |
| SPIR-V generator | `dm/third_party/ryujinx/src/Spv.Generator/LICENSE` |
| BC texture decoder | `dm/third_party/bcdec/LICENSE` |
| NVN interface declarations | `dm/linux/licenses/NVN-interface-MIT.txt` |
| deko3d-related interface code | `dm/linux/licenses/deko3d-zlib.txt` |
| Optional Rudroid WSI | Supplied separately with its source receipt, original notices and license texts |

Interface facts needed for compatibility are described in [DERIVED](docs/DERIVED.md). The original game executable, art, shaders, assets, saves and keys are not project source and are not distributed here.

The first public Linux commit is a reviewed source snapshot. It does not import the incomplete upstream history from the local shallow checkout.

## Import into Rudroid

The source import replayed the two published NX Linux commits under the original import path `nxload/` (now `crates/project/nx_loader/`), preserving author, author date and full source commit in each Git message. The Linux publication began at `7566c7538c3d7c424876c59bcddcfe5d9e11ceb5` and ended at `185ec919aced21c1077b1ade980ca387e8065484` at import. Its separate local public-main snapshot and shallow Android/iOS refs are outside that ancestry. The December 2 origin check found no NX Linux tags or GitHub Releases. The original upstream’s v2.3.6 release and newer Android main are separate from the imported fork.

The import covers Linux, shared host/graphics/service code, the shader translator and third-party source, the offline tools and their touch-layout helper. The Git selection excludes mobile distribution assets, historical device reports, platform packaging, private inputs and generated output. Interface fact tables are described in DERIVED. Additional vendor terms for FLIP and libdeflate are retained in `dm/third_party/flip/LICENSE` and `dm/third_party/libdeflate/COPYING`.

A separate commit carries the local nine modified files and five new source/fixture files based on the published tip. They cover GPU sharing, heap and map ownership, mount-boundary renames and thread handles. The imported adapter notes describe historical device observations. See [migration verification](MIGRATION.md) for checks of the relocated source.
