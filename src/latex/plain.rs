use anyhow::{Context as _, Result, ensure};

/// Text supplied by a user or a clipboard, never interpreted as LaTeX commands.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str(r"\textbackslash{}"),
            '~' => out.push_str(r"\textasciitilde{}"),
            '^' => out.push_str(r"\textasciicircum{}"),
            '#' | '$' | '%' | '&' | '_' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

pub fn valid_label(label: &str) -> bool {
    label
        .chars()
        .all(|c| c.is_alphanumeric() || ":._-/".contains(c))
}

/// Decode only the plain text syntax we can round-trip safely.
pub fn unescape(mut txt: &str) -> Result<String> {
    let mut result = String::new();
    while !txt.is_empty() {
        if let Some(rest) = txt.strip_prefix(r"\textbackslash{}") {
            result.push('\\');
            txt = rest;
        } else if let Some(rest) = txt.strip_prefix(r"\textasciitilde{}") {
            result.push('~');
            txt = rest;
        } else if let Some(rest) = txt.strip_prefix(r"\textasciicircum{}") {
            result.push('^');
            txt = rest;
        } else if let Some(rest) = txt.strip_prefix('\\') {
            let ch = rest.chars().next().context("Unfinished text command")?;
            ensure!(r"#%&$_{}".contains(ch), "Text contains LaTeX commands");
            result.push(ch);
            txt = &rest[ch.len_utf8()..];
        } else {
            let ch = txt.chars().next().unwrap();
            ensure!(!"#%&$_{}~^".contains(ch), "Text contains TeX markup");
            result.push(ch);
            txt = &txt[ch.len_utf8()..];
        }
    }
    Ok(result)
}
