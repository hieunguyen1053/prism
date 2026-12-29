use super::lookup::{self, Target};
use super::*;
use anyhow::{Context as _, Result, bail, ensure};

pub enum Definition {
    File(String),
    Matches(String, Vec<Target>),
}

fn path_type(name: &str) -> Option<(&'static [&'static str], Kind)> {
    match name {
        s if input(s) => Some((&["tex", "ltx"], Kind::Tex)),
        "usepackage" | "RequirePackage" => Some((&["sty"], Kind::Style)),
        "documentclass" => Some((&["cls"], Kind::Style)),
        "addbibresource" | "bibliography" => Some((&["bib"], Kind::Bib)),
        _ => None,
    }
}

fn path_target(p: &Project, cmd: &str, name: &str) -> Result<Definition> {
    let (extensions, kind) = path_type(cmd).context("Unknown input type.")?;
    let root = p.main_file().unwrap_or_else(|| p.active.clone());
    let sources = Sources {
        files: p
            .files
            .iter()
            .filter(|e| e.kind == kind)
            .map(|e| (Path::new(&e.rel), e))
            .collect(),
        main_dir: Path::new(&root).parent().unwrap_or(Path::new("")),
    };
    let from = Path::new(&p.active).parent().unwrap_or(Path::new(""));
    let rel = sources
        .resolve(from, name, extensions)
        .with_context(|| format!("Missing or outside this project: {}", brief(name)))?;
    ensure!(
        project::project_path(&p.root, rel)?.is_file(),
        "The target file is no longer available."
    );
    Ok(Definition::File(rel.to_owned()))
}

fn macro_targets(p: &Project, cmd: &str) -> Vec<Target> {
    static DECL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"\\(?:\\|(?:(?:re)?newcommand|providecommand|DeclareRobustCommand|DeclareMathOperator|",
        r"(?:New|Renew|Provide|Declare)DocumentCommand|[egx]?def)\*?\s*(?:\{\s*)?(\\[a-zA-Z@]+))"
    )).unwrap()
    });
    let mut out = vec![];
    for f in p
        .files
        .iter()
        .filter(|e| matches!(e.kind, Kind::Tex | Kind::Style) && e.size <= 4 * 1024 * 1024)
    {
        let Some(source) = p.buffers.get(&f.rel).cloned().or_else(|| {
            project::read(&p.root, &f.rel)
                .ok()
                .map(|s| s.replace("\r\n", "\n"))
        }) else {
            continue;
        };
        let code = latex::code_only(&source);
        for hit in DECL
            .captures_iter(&code)
            .filter_map(|c| c.get(1))
            .filter(|m| m.as_str() == cmd)
        {
            let line = latex::line_col(&code, hit.start()).0;
            out.push(Target {
                path: f.rel.clone(),
                line,
                range: hit.range(),
                title: cmd.into(),
                description: brief(source.lines().nth(line - 1).unwrap_or_default()),
                formula: None,
            });
        }
    }
    out
}

pub fn resolve(p: &Project, bibs: Files, offset: usize) -> Result<Definition> {
    let source = p
        .buffers
        .get(&p.active)
        .context("Open a TeX document to go to a definition.")?;
    let code = latex::code_only(source);
    if let Some(key) = lookup::at(source, offset) {
        let targets = lookup::targets(p, bibs, &key)?;
        return Ok(Definition::Matches(key.name, targets));
    }
    for arg in args(&code).filter(|a| path_type(a.name).is_some()) {
        if arg.range.start <= offset && offset <= arg.range.end {
            let mut part = arg.range.start;
            for name in arg.value.split(',') {
                if part <= offset && offset <= part + name.len() {
                    return path_target(p, arg.name, name.trim());
                }
                part += name.len() + 1;
            }
        }
    }
    static CMD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\(?:[a-zA-Z@]+|.)").unwrap());
    if let Some(cmd) = CMD
        .find_iter(&code)
        .find(|m| m.start() <= offset && offset <= m.end())
    {
        let name = cmd.as_str();
        let command = &name[1..];
        if let Some(arg) = args(&code[cmd.start()..])
            .next()
            .filter(|a| a.name == command && !a.value.contains(','))
        {
            if path_type(command).is_some() {
                return path_target(p, command, arg.value);
            }
            if let Some(kind) = lookup::command(command)
                && let Some(key) = lookup::keys(&arg, kind).into_iter().next()
            {
                let targets = lookup::targets(p, bibs, &key)?;
                return Ok(Definition::Matches(key.name, targets));
            }
        }
        return Ok(Definition::Matches(name.to_owned(), macro_targets(p, name)));
    }
    bail!("Place the caret on a citation, reference, command or included file.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_only_navigation_prefers_open_definitions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        project::atomic_write(&root.join("main.tex"), b"")?;
        project::atomic_write(&root.join("parts/one.tex"), br"\newcommand{\disk}{}")?;
        project::atomic_write(&root.join("macros.sty"), br"\def\same#1{#1}")?;
        let source = r"\documentclass{article}
\input{parts/one}
\input{../one}
\input{/parts/one}
\input{missing}
\myName \disk \same \ref{thing}";
        let open = r"% \def\myName{}
\newcommand*{\myName}{A} \DeclareRobustCommand{\same}{B}
\label{thing}";
        let p = Project {
            files: project::scan(&root)?,
            root,
            selected: None,
            active: "main.tex".into(),
            buffers: Files::from([
                ("main.tex".into(), source.into()),
                ("parts/one.tex".into(), open.into()),
            ]),
        };
        let query = |name: &str| resolve(&p, Files::new(), source.find(name).unwrap() + 1);
        assert!(matches!(query("parts/one")?,Definition::File(ref file) if file=="parts/one.tex"));
        for path in ["../one", "/parts/one", "missing"] {
            assert!(query(path).is_err())
        }
        for (key, count) in [("myName", 1), ("disk", 0), ("same", 2), ("thing", 1)] {
            let Definition::Matches(name, matches) = query(key)? else {
                panic!()
            };
            assert_eq!(matches.len(), count);
            if key == "myName" {
                assert_eq!(&open[matches[0].range.clone()], name);
                assert_eq!(matches[0].line, 2);
            }
        }
        Ok(())
    }
}
