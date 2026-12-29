"""Relocate shared native dependencies in the staged macOS app."""
from pathlib import Path
import shutil
import subprocess
import sys

contents = Path(sys.argv[1]) / "Contents"
frameworks = contents / "Frameworks"
frameworks.mkdir()
licenses = contents / "Resources/licenses"
sources = {}


def dependencies(path):
    output = subprocess.check_output(["otool", "-L", path], text=True)
    for line in output.splitlines()[1:]:
        yield line.strip().split(" (compatibility version", 1)[0]


def relocate(source, dest, library=False):
    changes = []
    if library:
        changes.extend(["-id", f"@loader_path/{dest.name}"])
    for i, name in enumerate(dependencies(source)):
        if (library and i == 0) or name.startswith(("/System/Library/", "/usr/lib/")):
            continue
        # Homebrew uses both @loader_path and @rpath for sibling libraries.
        if name.startswith(("@loader_path/", "@rpath/")):
            origin = source.parent / name.split("/", 1)[1]
        else:
            origin = Path(name)
        if not origin.is_absolute() or not origin.is_file():
            raise ValueError(f"Cannot resolve {name} from {source}")
        target = frameworks / origin.name
        if target not in sources:
            sources[target] = origin.resolve()
            shutil.copyfile(origin, target)
            target.chmod(0o755)
            # Native notices are separate from Cargo's dependency metadata.
            package = origin.resolve().parent.parent
            for item in package.iterdir():
                if item.is_file() and item.name.lower().startswith(("license", "copying", "copyright")):
                    shutil.copyfile(item, licenses / f"{package.parent.name}-{item.name}")
            relocate(origin, target, True)
        elif sources[target] != origin.resolve():
            raise ValueError(f"Conflicting libraries for {target.name}")
        relative = "@loader_path/" if library else "@loader_path/../Frameworks/"
        if name != relative + target.name:
            changes.extend(["-change", name, relative + target.name])
    if changes:
        subprocess.run(["install_name_tool", *changes, dest], check=True)


# Both executables can link Homebrew zlib. Reuse one copy and its notices.
for executable in ("MacOS/prism", "Resources/prism-compiler"):
    path = contents / executable
    relocate(path, path)
