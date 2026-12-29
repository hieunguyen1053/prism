"""Generate an offline, versioned notice file from this build's dependencies."""
from pathlib import Path
import json
import sys

_, *metadata_paths, output_path = sys.argv
packages = {p["id"]: p for path in metadata_paths
            for p in json.loads(Path(path).read_text(encoding="utf-8"))["packages"]}.values()
grouped = {}
out = Path(output_path).open("w", encoding="utf-8")
print("Prism dependency notices\n", file=out)

def record(label, root):
    for path in sorted(root.iterdir()):
        if not path.name.lower().startswith(("copying", "copyright", "license", "licence", "licensing", "notice")):
            continue
        if path.is_file():
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            if text:
                grouped.setdefault(text, []).append(label)

print("Rust crates, including build dependencies\n", file=out)
for p in sorted(packages, key=lambda p: (p["name"].lower(), p["version"])):
    if p["name"] in ("prism", "prism-compiler", "prism-compiler-protocol"):
        continue
    label = f"{p['name']} {p['version']}"
    print(label, p["license"] or "See distribution", p["repository"] or "", file=out)
    root = Path(p["manifest_path"]).parent
    record(label, root)
    if p["name"] == "mupdf-sys":
        record("MuPDF", root / "mupdf")
        for lib in sorted((root / "mupdf/thirdparty").iterdir()):
            if lib.is_dir():
                record(f"MuPDF / {lib.name}", lib)

print("\nLicense files and notices supplied with the distributions", file=out)
for body, names in grouped.items():
    print("\n" + "-" * 75 + "\n" + ", ".join(sorted(set(names))) + "\n", body, sep="\n", file=out)
out.close()
