"""Populate the distribution seed from Prism's fixtures alone, then verify offline."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

root = Path(__file__).resolve().parent.parent
work = root / ".work"
cache = work / "vendor/tex-cache"
worker = work / "vendor" / ("prism-compiler.exe" if os.name == "nt" else "prism-compiler")
templates = root / "assets/templates"


def type_one_map(tree, bundle):
    """Keep the pinned ReTeX font map and add only our extra Type 1 fonts."""
    host = subprocess.check_output(["rustc", "--print", "host-tuple"], text=True).strip()
    overrides = ["--config", str(work / "retex-bib.toml")] if os.name == "nt" else []
    metadata = json.loads(subprocess.check_output([
        "cargo", *overrides, "metadata", "--manifest-path", str(root / "crates/prism-compiler/Cargo.toml"),
        "--locked", "--offline", "--format-version", "1", "--filter-platform", host,
    ]))
    package = next(p for p in metadata["packages"] if p["name"] == "retex-data")
    archive = next(Path(package["manifest_path"]).parent.glob("retex-core-*.tar.xz"))
    path = "fonts/map/pdftex/updmap/pdftex.map"
    with tarfile.open(archive, "r:xz") as data:
        member = next(m for m in data if m.isfile() and m.name.endswith("/texmf-var/" + path))
        core = data.extractfile(member).read()
    # A virtual font's metric name can differ from its .pfb filename. Include
    # the original map entries so ReTeX can resolve the encoding and outlines.
    extra = []
    for line in (bundle / "pdftex.map").read_bytes().splitlines():
        if line.startswith((b"SourceSansPro-", b"FontAwesome--")):
            metric = line.split()[0].decode("ascii") + ".tfm"
            if (tree / "fonts/tfm/prism" / metric).is_file():
                extra.append(line)
    target = tree / path
    target.parent.mkdir(parents=True)
    target.write_bytes(b"\n".join([core, *extra, b""]))


def template_tree(tmp):
    """Expose only portable gallery assets to ReTeX, never XeTeX's formats or kernel."""
    hashes = (cache / "bundles/hashes").glob("*default_bundle_v*.tar")
    digest = max(hashes, key=lambda p: p.stat().st_mtime_ns).read_text().strip()
    if len(digest) != 64 or not all(c in "0123456789abcdef" for c in digest):
        raise SystemExit("Invalid TeX resource bundle identifier")
    bundle = cache / "bundles/data" / digest
    tree = tmp / "prism-texmf"
    for folder, patterns in {
        "tex/latex": """
            IEEEtran.cls extarticle.cls tikzposter.cls tikzposter*.tex
            a0size.sty abstract.sty ae.sty cite.sty comment.sty cuted.sty
            fontawesome.sty fontawesomesymbols-*.tex fullpage.sty
            hyph-la.tex loadhyph-la.tex lipsum.sty lipsum.ltd.tex
            marvosym.sty outline.sty parskip.sty sectsty.sty sourcesanspro.sty
            t1aer.fd wrapfig.sty ly1enc.def ly1ptm.fd mweights.sty
            ufontawesome*.fd T1SourceSansPro-TLF.fd TS1SourceSansPro-TLF.fd
        """,
        "fonts/opentype": "FontAwesome.otf SourceSansPro-*.otf texgyretermes-*.otf",
        "fonts/tfm": "ae*.tfm *lm*.tfm pzdr.tfm tcrm*.tfm ecrm*.tfm SourceSansPro-*.tfm FontAwesome--*.tfm",
        "fonts/vf": "ae*.vf SourceSansPro-*.vf",
        "fonts/type1": "lm*.pfb FontAwesome.pfb SourceSansPro-*.pfb",
        "fonts/enc": "fontawesome*.enc a_*.enc",
    }.items():
        dest = tree / folder / "prism"
        dest.mkdir(parents=True)
        for pattern in patterns.split():
            for source in bundle.glob(pattern):
                if source.is_file() and not source.is_symlink():
                    shutil.copyfile(source, dest / source.name)
    shutil.copyfile(root / "crates/prism-compiler/resources/hyph-vi.tex",
                    tree / "tex/latex/prism/hyph-vi.tex")
    type_one_map(tree, bundle)
    target = cache / tree.name
    if target.exists():
        shutil.rmtree(target)
    tree.rename(target)


def check(src, tmp, args):
    template = src.parent.parent == templates
    name = src.parent.name if src.stem == "main" else src.stem
    if template:
        name = "template-" + name
    print(f"Checking TeX resources for {name}", flush=True)
    folder = tmp / name
    if template:
        shutil.copytree(src.parent, folder)
    else:
        folder.mkdir()
        shutil.copyfile(src, folder / "main.tex")
        for bib in src.parent.glob("*.bib"):
            shutil.copyfile(bib, folder / bib.name)
    log = work / "logs" / f"tex-{name}.log"

    def build(downloads=False):
        with tempfile.TemporaryDirectory(dir=tmp) as out:
            output = Path(out)
            request = dict(engine="tectonic", mode="Full", root=folder, input=folder / "main.tex",
                           output=output, cache=cache, downloads=downloads)
            env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR") if k in os.environ}
            env.update(PATH=str(tmp / "no-tools"), LANG="en_US.UTF-8", HOME=out, TMPDIR=out,
                       TEMP=out, TMP=out, USERPROFILE=out, TECTONIC_CACHE_DIR=str(cache))
            with log.open("wb") as stream:
                result = subprocess.run([worker], cwd=out, env=env, timeout=1200 if downloads else 240,
                                        input=json.dumps(request, default=str).encode(),
                                        stdout=stream, stderr=subprocess.STDOUT)
            if result.returncode or (template and b"errors were issued by BibTeX" in log.read_bytes()):
                return False
            for ext in ("pdf", "synctex.gz"):
                file = output / f"main.{ext}"
                if not file.is_file() or not file.stat().st_size:
                    return False
            if template and args.previews and not downloads:
                shutil.copyfile(output / "main.pdf", src.parent.with_suffix(".pdf"))
            return True

    if not build():
        if args.offline or not any(build(True) for _ in range(3)) or not build():
            raise SystemExit("\n".join(log.read_text(errors="replace").splitlines()[-24:]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--previews", action="store_true")
    options = parser.parse_args()
    for folder in (work, work / "logs", work / "vendor", cache):
        if folder.is_symlink():
            raise SystemExit(f"Unexpected symlink at {folder}")
        folder.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="tex-check-", dir=work) as directory:
        for pattern in ("tests/fixtures/*/main.tex", "tests/tex-resources/*.tex", "assets/templates/*/main.tex"):
            for source in sorted(root.glob(pattern)):
                check(source, Path(directory), options)
        template_tree(Path(directory))
