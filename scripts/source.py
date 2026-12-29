"""Create the companion source archive from build inputs, even before the first commit."""
from pathlib import Path
from stat import S_IFREG
import sys
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parent.parent
FIXED = (
    ".cargo/config.toml", ".gitignore", ".github/FUNDING.yml",
    ".github/workflows/desktop.yml", ".github/workflows/release.yml",
    "AGENTS.md", "Cargo.lock", "Cargo.toml",
    "LICENSE", "README.md", "build.rs", "scripts/prism", "scripts/prism.ps1", "packaging/Info.plist",
    "packaging/Prism.nsi", "packaging/com.logitropic.prism.desktop",
    "assets/Prism.icns", "assets/logitropic.svg", "assets/palette.json", "assets/patterns.txt",
)
PATTERNS = (
    "packaging/releases/*.md", "crates/*/Cargo.toml", "crates/prism-compiler/Cargo.lock",
    "crates/*/build.rs", "crates/*/src/**/*.rs", "crates/*/tests/**/*.rs", "crates/*/resources/*.tex",
    "locales/*.json", "src/**/*.rs", "src/agent/*.sb", "src/conversation/research/*.md", "patches/*.patch", "scripts/*.sh", "scripts/*.ps1", "scripts/*.py",
    "assets/fonts/*.ttf", "assets/mcp/*.svg", "assets/templates/*.pdf",
    "assets/templates/**/*.tex", "assets/templates/**/*.bib", "assets/templates/**/*.png",
    "tests/fixtures/*/main.tex",
    "tests/fixtures/*/*.bib", "tests/documents/*", "tests/tex-resources/*.tex", "tests/*.py", "licenses/*.txt",
)


def inputs():
    paths = {ROOT / item for item in FIXED}
    for pattern in PATTERNS:
        matches = list(ROOT.glob(pattern))
        if not matches:
            raise SystemExit(f"Missing source inputs for {pattern}")
        paths.update(matches)
    for path in sorted(paths):
        if not path.is_file() or path.resolve() != path:
            raise SystemExit(f"Refusing unexpected source path {path}")
        relative = path.relative_to(ROOT)
        if any(part.startswith(".") for part in relative.parts) and str(relative) not in FIXED:
            raise SystemExit(f"Unexpected hidden source file {path}")
        yield f"Prism/{relative.as_posix()}", path


def build(destination):
    # Use a fixed timestamp and explicit modes. Do not copy local metadata,
    # extended attributes, caches, credentials, profiles, or project directories.
    expected = dict(inputs())
    with ZipFile(destination, "x") as archive:
        for name, path in expected.items():
            entry = ZipInfo(name)
            entry.create_system = 3
            executable = name == "Prism/scripts/prism" or name.endswith(".sh")
            entry.external_attr = (S_IFREG | (0o755 if executable else 0o644)) << 16
            archive.writestr(entry, path.read_bytes(), compress_type=ZIP_DEFLATED, compresslevel=9)
    with ZipFile(destination) as archive:
        if list(expected) != archive.namelist():
            raise SystemExit("Source manifest mismatch")
        for name, path in expected.items():
            if archive.read(name) != path.read_bytes():
                raise SystemExit(f"Source changed during packaging: {name}")
    print(f"Verified {len(expected)} source files.")


if __name__ == "__main__":
    build(Path(sys.argv[1]))
