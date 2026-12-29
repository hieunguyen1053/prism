//! Conservative defaults for the file picker. TeX paths can be programs, so
//! never expand a macro here or look up a path outside the snapshot inventory.
use super::*;
use crate::{latex, project::Sources};
use std::collections::HashSet;

const IMAGES: &[&str] = &[
    "pdf", "png", "jpg", "jpeg", "eps", "svg", "PDF", "PNG", "JPG", "JPEG",
];

fn target(arg: &references::Arg<'_>) -> Option<&'static [&'static str]> {
    Some(match arg.name {
        name if references::input(name) => &["tex", "ltx"],
        _ if health::resources(arg) => &["bib"],
        "usepackage" | "RequirePackage" | "RequirePackageWithOptions" => &["sty"],
        "documentclass" | "LoadClass" | "LoadClassWithOptions" => &["cls"],
        "bibliographystyle" => &["bst"],
        "includegraphics" | "includesvg" | "includepdf" | "pgfimage" => IMAGES,
        "lstinputlisting" | "verbatiminput" | "inputtable" | "pgfplotstableread" => &[],
        "setmainfont" | "setsansfont" | "setmonofont" => &["otf", "ttf"],
        _ => return None,
    })
}

fn joined(dir: &str, name: &str) -> String {
    if dir.is_empty() || dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

fn dynamic(name: &str) -> bool {
    name.contains(['#', '\\', '{', '}', '$', '\n', '~'])
}

pub(super) fn dependencies(
    project: &Project,
    main: &str,
    recorded: &[String],
    report: &mut PreflightReport,
    cancel: &AtomicBool,
) -> Result<HashSet<String>> {
    let sources = Sources {
        files: project
            .files
            .iter()
            .map(|e| (Path::new(&e.rel), e))
            .collect(),
        main_dir: Path::new(main).parent().unwrap_or(Path::new("")),
    };
    let mut used = HashSet::new();
    let mut pending = vec![main];
    // Only consider project inputs which passed the privacy filter. Scan
    // dynamically loaded chapters for their own figures and references too.
    pending.extend(recorded.iter().filter_map(|name| {
        sources
            .files
            .get(Path::new(name))
            .filter(|e| e.kind != Kind::Folder)
            .map(|e| e.rel.as_str())
    }));
    let mut graphics = Vec::new();
    let mut search = Vec::new();
    while let Some(path) = pending.pop() {
        active(cancel)?;
        if !used.insert(relative(path)) {
            continue;
        }
        let Some(file) = sources.files.get(Path::new(path)) else {
            continue;
        };
        if !matches!(file.kind, Kind::Tex | Kind::Style)
            && !path.ends_with(".tikz")
            && !path.ends_with(".pdf_tex")
        {
            continue;
        }
        if file.size > 4 * 1024 * 1024 {
            report.add(path, 1, tr!("submit.dynamic").into(), "info");
            continue;
        }
        let from = Path::new(path).parent().unwrap_or(Path::new(""));
        let text = project::read(&project.root, path)?;
        let code = latex::code_only(&text);
        let lines: Vec<_> = code.match_indices('\n').map(|(i, _)| i).collect();
        // Plain TeX also accepts an unbraced filename. This fallback matters
        // when a failed preflight could not produce an input map.
        static BARE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r#"(?:^|[^\\])\\input\s+("[^"\r\n]+"|[^\s{}%\\"]+)"#).unwrap()
        });
        for hit in BARE.captures_iter(&code) {
            if !dynamic(&hit[1])
                && let Some(dep) = sources.resolve(from, &hit[1], &["tex", "ltx"])
            {
                pending.push(dep);
            }
        }
        for arg in references::args(&code) {
            let line = lines.partition_point(|&i| i < arg.range.start) + 1;
            if arg.name == "graphicspath" {
                for dir in arg
                    .value
                    .split('}')
                    .filter_map(|s| s.trim().strip_prefix('{'))
                {
                    if !dynamic(dir) {
                        search.push(dir.to_string());
                    }
                }
                continue;
            }
            if matches!(arg.name, "import" | "subimport" | "inputminted") {
                // These commands take a second mandatory argument.
                let tail = code[arg.range.end..]
                    .trim_start()
                    .strip_prefix('}')
                    .unwrap_or("")
                    .trim_start();
                let second = tail.strip_prefix('{').and_then(|s| s.split_once('}'));
                let dir = if arg.name == "inputminted" {
                    ""
                } else {
                    arg.value
                };
                if let Some((name, _)) = second
                    && !dynamic(dir)
                    && !dynamic(name)
                    && let Some(dep) = sources.resolve(from, &joined(dir, name), &["tex"])
                {
                    pending.push(dep);
                } else {
                    report.add(path, line, tr!("submit.dynamic").into(), "info");
                }
                continue;
            }
            let Some(exts) = target(&arg) else { continue };
            if dynamic(arg.value) {
                report.add(path, line, tr!("submit.dynamic").into(), "info");
                continue;
            }
            if exts == IMAGES {
                graphics.push((path, line, arg.value.trim_matches('"').to_owned()));
                continue;
            }
            for name in arg.value.split(',') {
                if let Some(dep) = sources.resolve(from, name, exts) {
                    pending.push(dep);
                } else if health::resources(&arg) {
                    report.add(path, line, tr!("latex.input", path = name), "warning");
                }
            }
        }
    }
    // A shared preamble can declare graphicspath after the chapter referencing it
    // in traversal order. Resolve artwork once all those paths are known.
    for (path, line, name) in graphics {
        let from = Path::new(path).parent().unwrap_or(Path::new(""));
        let image = sources.resolve(from, &name, IMAGES).or_else(|| {
            search
                .iter()
                .find_map(|dir| sources.resolve(from, &joined(dir, &name), IMAGES))
        });
        if let Some(dep) = image {
            used.insert(relative(dep));
        } else {
            report.add(path, line, tr!("latex.input", path = name), "warning");
        }
    }
    Ok(used)
}
