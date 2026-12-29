"""Work around retex-bib's reserved AUX filename without touching Cargo's registry."""
import hashlib
from io import BytesIO
import os
from pathlib import Path, PurePosixPath
import tarfile
from tempfile import TemporaryDirectory
import tomllib
from urllib.request import urlopen


def archive_bytes(archive):
    cargo = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    cached = next((cargo / "registry/cache").glob(f"*/{archive}"), None)
    if cached:
        return cached.read_bytes()
    if os.environ.get("CARGO_NET_OFFLINE", "").lower() in ("true", "1"):
        raise SystemExit(f"Offline build requires a cached {archive}")
    with urlopen(f"https://static.crates.io/crates/retex-bib/{archive}", timeout=60) as response:
        return response.read()


def unpack(data, name, target):
    # Rename before writing any files. Windows cannot even create aux.rs.
    with tarfile.open(fileobj=BytesIO(data), mode="r:gz") as archive:
        for member in archive:
            if not member.isfile():
                continue
            path = PurePosixPath(member.name).relative_to(name)
            if ".." in path.parts or "\\" in member.name or ":" in member.name:
                raise SystemExit(f"Invalid crate path {member.name}")
            if path.as_posix() == "src/bibtex/aux.rs":
                path = path.with_name("auxiliary.rs")
            output = target / path
            output.parent.mkdir(parents=True, exist_ok=True)
            with output.open("xb") as dest:
                dest.write(archive.extractfile(member).read())
    module = target / "src/bibtex/mod.rs"
    source = module.read_bytes()
    if source.count(b"mod aux;") != 1 or not (module.parent / "auxiliary.rs").is_file():
        raise SystemExit("Review the Windows filename workaround for this retex-bib version")
    module.write_bytes(source.replace(b"mod aux;", b'#[path = "auxiliary.rs"]\nmod aux;'))


def prepare(root):
    work = root / ".work"
    lock = tomllib.loads((root / "crates/prism-compiler/Cargo.lock").read_text(encoding="utf-8"))
    package, = (p for p in lock["package"] if p["name"] == "retex-bib")
    name = f'retex-bib-{package["version"]}'
    checksum = package["checksum"]
    target = work / f"{name}-{checksum[:12]}"
    with TemporaryDirectory(dir=work) as tmp:
        if not target.exists():
            data = archive_bytes(f"{name}.crate")
            if hashlib.sha256(data).hexdigest() != checksum:
                raise SystemExit(f"Crate hash mismatch for {name}")
            staging = Path(tmp) / name
            unpack(data, name, staging)
            staging.rename(target)
        # Cargo resolves paths relative to the parent of the config directory.
        config = Path(tmp) / "retex-bib.toml"
        config.write_text(f'paths = [".work/{target.name}"]\n', encoding="utf-8")
        config.replace(work / config.name)


if __name__ == "__main__":
    prepare(Path(__file__).resolve().parent.parent)
