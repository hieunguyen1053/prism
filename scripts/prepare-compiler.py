"""Prepare verified, checkout-local compiler dependencies without editing Cargo's registry."""
import hashlib
from io import BytesIO
import os
from pathlib import Path, PurePosixPath
import subprocess
import tarfile
from tempfile import TemporaryDirectory
from urllib.request import urlopen


# Cargo omits registry checksums for path patches. Keep the original pins here.
TECTONIC = (
    ("tectonic", "0.17.0", "6d323fa8790f75cd903c1f4501b0eac6d8165b4ba4a32113fedd0ea9db88fcb2"),
    ("tectonic_bundles", "0.4.2", "e6d4732f636dabf8b6285b5f407ff9a630f215c77847ae4942d3a938e7ea5b67"),
)


def archive_bytes(crate, archive):
    cargo = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    cached = next((cargo / "registry/cache").glob(f"*/{archive}"), None)
    if cached:
        return cached.read_bytes()
    if os.environ.get("CARGO_NET_OFFLINE", "").lower() in ("true", "1"):
        raise SystemExit(f"Offline build requires a cached {archive}")
    with urlopen(f"https://static.crates.io/crates/{crate}/{archive}", timeout=60) as response:
        return response.read()


def unpack(crate, version, checksum, target):
    name = f"{crate}-{version}"
    data = archive_bytes(crate, f"{name}.crate")
    if hashlib.sha256(data).hexdigest() != checksum:
        raise SystemExit(f"Crate hash mismatch for {name}")
    with tarfile.open(fileobj=BytesIO(data), mode="r:gz") as archive:
        for member in archive:
            if not member.isfile():
                continue
            path = PurePosixPath(member.name).relative_to(name)
            if ".." in path.parts or "\\" in member.name or ":" in member.name:
                raise SystemExit(f"Invalid crate path {member.name}")
            # Windows cannot even create aux.rs.
            if crate == "retex-bib" and path.as_posix() == "src/bibtex/aux.rs":
                path = path.with_name("auxiliary.rs")
            output = target / path
            output.parent.mkdir(parents=True, exist_ok=True)
            with output.open("xb") as dest:
                dest.write(archive.extractfile(member).read())


def prepare_tectonic(root):
    work = root / ".work"
    target = work / "tectonic-zip9"
    # The crate archives use LF even on a Windows checkout with autocrlf.
    patch = (root / "patches/tectonic-zip9.patch").read_bytes().replace(b"\r\n", b"\n")
    pins = b"".join(bytes.fromhex(sha) for _, _, sha in TECTONIC)
    signature = hashlib.sha256(patch + pins).hexdigest()
    marker = target / ".prism-build"
    if target.is_symlink() or marker.is_symlink() or (target.exists() and not marker.is_file()):
        raise SystemExit(f"Unexpected compiler source directory {target}")
    if marker.is_file() and marker.read_text(encoding="ascii") == signature:
        if all((target / crate / "Cargo.toml").is_file() for crate, _, _ in TECTONIC):
            return
    with TemporaryDirectory(dir=work) as tmp:
        staging = Path(tmp) / "src"
        for crate, version, checksum in TECTONIC:
            unpack(crate, version, checksum, staging / crate)
        directory = staging.relative_to(root).as_posix()
        subprocess.run(
            ["git", "-c", "core.autocrlf=false", "apply", f"--directory={directory}"],
            input=patch, cwd=root, check=True,
        )
        (staging / marker.name).write_text(signature, encoding="ascii")
        if target.exists():
            target.rename(Path(tmp) / "old")
        staging.rename(target)


def prepare_windows(root):
    import tomllib

    work = root / ".work"
    lock = tomllib.loads((root / "crates/prism-compiler/Cargo.lock").read_text(encoding="utf-8"))
    package, = (p for p in lock["package"] if p["name"] == "retex-bib")
    name = f'retex-bib-{package["version"]}'
    checksum = package["checksum"]
    target = work / f"{name}-{checksum[:12]}"
    with TemporaryDirectory(dir=work) as tmp:
        if not target.exists():
            staging = Path(tmp) / name
            unpack("retex-bib", package["version"], checksum, staging)
            module = staging / "src/bibtex/mod.rs"
            source = module.read_bytes()
            if source.count(b"mod aux;") != 1 or not (module.parent / "auxiliary.rs").is_file():
                raise SystemExit("Review the Windows filename workaround for this retex-bib version")
            module.write_bytes(source.replace(b"mod aux;", b'#[path = "auxiliary.rs"]\nmod aux;'))
            staging.rename(target)
        # Cargo resolves paths relative to the parent of the config directory.
        config = Path(tmp) / "retex-bib.toml"
        config.write_text(f'paths = [".work/{target.name}"]\n', encoding="utf-8")
        config.replace(work / config.name)


if __name__ == "__main__":
    root = Path(__file__).resolve().parent.parent
    prepare_tectonic(root)
    if os.name == "nt":
        prepare_windows(root)
