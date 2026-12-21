#!/usr/bin/env python3
# INPUT: Maintained Linux, shared host/graphics and service source files.
# OUTPUT: SHA256 identity for the native runtime's source inputs.
# POS: Source identity shared by the production build and package gate.
import hashlib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
PRIVATE_GENERATED={'dm_vault_tab.h','dm_hud_exp.h','dm_bright_levels.inc'}

def shared_inputs(crates):
    linux = crates / 'capability/linux'
    memory = linux / 'proc_memory'
    asm = memory / 'nx_meminfo.S'
    sources = [memory / name for name in ('nx.rs', 'src/lib.rs', 'emit.sh')]
    header = asm.read_bytes().splitlines()[1:4]
    expected = [b'// ' + hashlib.sha256(p.read_bytes()).hexdigest().encode()
                + b'  ' + p.relative_to(memory).as_posix().encode() for p in sources]
    if header != expected:
        raise ValueError('Stale nx_meminfo.S: regenerate with docker-rust.sh proc-memory-asm')
    return [linux/'sdl_wayland/window.c', linux/'sdl_wayland/window.h',
            linux/'soft_keyboard/soft_keyboard.h', linux/'status_hud/gles.c', linux/'status_hud/gles.h',
            linux/'status_hud/metrics.c', linux/'status_hud/metrics.h',
            linux/'status_hud/status_hud.c', linux/'status_hud/status_hud.h',
            linux/'vulkan_bc/bc_sampling.h', asm, *sources]

def source_revision():
    files=[]
    for directory in ('dm/linux','dm/host','dm/gfx','dm/android'):
        for path in (ROOT/directory).rglob('*'):
            relative=path.relative_to(ROOT)
            if any(p in {'out','tests','bin','obj','__pycache__'} for p in relative.parts): continue
            if path.name in PRIVATE_GENERATED: continue
            if path.is_file() and (path.suffix in {'.c','.h','.inc','.S'} or path.name in {'Makefile','build.sh','build_revision.py','runtime_identity.py'}):
                if path.is_symlink(): raise ValueError('linked runtime source input')
                files.append(path)
    files.append(ROOT/'dm/third_party/bcdec/bcdec.h')
    crates = ROOT.parents[1]
    files.extend(shared_inputs(crates))
    digest=hashlib.sha256()
    for path in sorted(files):
        if path.is_symlink(): raise ValueError('linked runtime source input')
        base = ROOT if ROOT in path.parents else crates
        name=path.relative_to(base).as_posix().encode();data=path.read_bytes()
        digest.update(len(name).to_bytes(4,'little'));digest.update(name)
        digest.update(len(data).to_bytes(8,'little'));digest.update(data)
    return digest.hexdigest()

if __name__=='__main__': print(source_revision())
