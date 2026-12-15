"""Relocate the release app's non-system Mach-O dependencies before signing."""
from pathlib import Path
import os
import shutil
import subprocess
import sys

contents = Path(sys.argv[1]).resolve()
frameworks = contents / 'Frameworks'
frameworks.mkdir(exist_ok=True)
seen = {}

def run(*args):
    subprocess.run(args, check=True)

def sign(path):
    identity = os.environ.get("VALOR_MAC_SIGN_IDENTITY") or "-"
    options = ["--timestamp", "--options", "runtime"] if identity != "-" else []
    run("codesign", "--force", *options, "--sign", identity, path)

def bundle(source, dest):
    links = subprocess.check_output(['otool', '-L', source], text=True).splitlines()[1:]
    edits = []
    if dest.parent == frameworks:
        edits.extend(['-id', '@rpath/' + dest.name])
        links = links[1:]  # LC_ID_DYLIB
    for line in links:
        name = line.strip().split(' (compatibility version')[0]
        if name.startswith(('/System/', '/usr/lib/')):
            continue
        path = Path(name.replace('@loader_path', str(source.parent)).replace('@rpath', str(source.parent)))
        if not path.is_absolute() or not path.is_file():
            raise RuntimeError(f'Cannot resolve {name} in {source}')
        lib = frameworks / path.name
        if lib not in seen:
            seen[lib] = path.resolve()
            shutil.copyfile(path, lib)
            lib.chmod(0o755)
            bundle(path, lib)
        elif seen[lib] != path.resolve():
            raise RuntimeError(f'Conflicting libraries for {lib}')
        edits.extend(['-change', name, '@executable_path/../Frameworks/' + lib.name])
    if edits:
        run('install_name_tool', *edits, dest)
    if dest.parent == frameworks:
        sign(dest)

main = contents / 'MacOS/Valor'
bundle(main, main)
print(f'Bundled {len(seen)} shared libraries')

for tool in ('ffmpeg', 'ffprobe'):
    binary = shutil.which(tool)
    if not binary:
        raise RuntimeError(f'Missing {tool} on build machine')
    dest = contents / 'MacOS' / tool
    shutil.copyfile(binary, dest)
    dest.chmod(0o755)
    bundle(Path(binary).resolve(), dest)
    sign(dest)
    run(dest, '-version')
