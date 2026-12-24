//! Each schema is generated from the Rust type we actually deserialize.
//! An allowlist restricts both publication and dispatch, including old saved commands.
use super::*;
use schemars::{JsonSchema, schema_for};
use serde::Deserialize;

fn schema<T: JsonSchema>() -> Value {
    let mut s = json!(schema_for!(T));
    let obj = s.as_object_mut().unwrap();
    obj.remove("$schema");
    obj.remove("title");
    obj.insert("additionalProperties".into(), json!(false));
    let fields = obj
        .entry("properties")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .unwrap();
    for field in fields.values_mut() {
        // JSON Schema permits schemars' Rust integer formats. The strict
        // Responses schema subset does not recognize "uint" or "uint64".
        if let Some(map) = field.as_object_mut() {
            map.remove("format");
        }
    }
    // OpenAI strict mode requires all fields. Optional parameters admit null.
    let required = json!(fields.keys().collect::<Vec<_>>());
    obj.insert("required".into(), required);
    s
}

macro_rules! registry {
    ($($name:ident { $($field:ident : $ty:ty),* } => $description:literal;)+) => {
        $(
            #[derive(Deserialize, JsonSchema, Debug)]
            #[serde(deny_unknown_fields)]
            pub(super) struct $name { $(pub $field: $ty,)* }
        )+

        #[derive(Debug)]
        pub(super) enum Tool { $($name($name),)+ }

        impl Tool {
            pub fn parse(name: &str, args: &str, allowed: &[String]) -> Result<Self> {
                ensure!(permits(allowed, name), "Tool not allowed for this command");
                match name {
                    $(stringify!($name) => Ok(Self::$name(serde_json::from_str(args)
                        .with_context(|| format!("Invalid {name} arguments"))?)),)+
                    _ => bail!("Unknown tool"),
                }
            }
        }

        fn definitions() -> Vec<(&'static str, &'static str, Value)> {
            vec![$((stringify!($name), $description, schema::<$name>())),+]
        }
    };
}

registry! {
    Read { file_path: String, offset: Option<usize>, limit: Option<usize>, pages: Option<String> }
        => "Read project files, external_N/ files or exact attachment references. Text and converted Markdown use 1-based offset and limit (default 2000, maximum 4000). Office, OpenDocument, RTF, EPUB and CSV convert locally. For raw editable CSV, set offset=1 and a limit. Images return visual content. PDF pages always include images. Use pages like '3' or '3-5' (1-based, max 20 pages). Required above 10 pages. Never use a script to extract documents.";
    Write { file_path: String, content: String }
        => "Create or replace a complete editable text file inside this project. A current Read is required before overwriting a file. Prefer Edit for partial changes.";
    Edit { file_path: String, old_string: String, new_string: String, replace_all: Option<bool> }
        => "Read this file first. Use a targeted Read if truncated or changed. Replace an exact, unique non-empty literal span including spaces, tabs and indentation. Omit the line-number prefix and two separator spaces from Read. Include surrounding text for ambiguous matches. Set replace_all=true only to replace every occurrence of the same span in one file (default false). An empty new_string deletes it. Call Edit again for different replacements.";
    Glob { pattern: String }
        => "List relative project and additional read-only folder paths matching a glob, such as **/*.tex.";
    Grep { pattern: String, glob: Option<String>, ignore_case: Option<bool> }
        => "Search text sources with a regular expression, optionally constrained by a glob and case-insensitive matching.";
    Compile {}
        => "Build the main LaTeX document using Prism's Tectonic compiler. Wait for the result. Check ReadCompileErrors for exact diagnostics.";
    ReadCompileErrors {}
        => "Read errors, warnings, locations and log context from the most recent compilation. Never assume an old PDF means success.";
    ExportPDF { file_path: String }
        => "Export the current successful build to a relative .pdf path inside the project, such as exports/paper.pdf. Use only when asked. Prism requests approval before overwriting.";
    AskUserQuestion { question: String, options: Vec<String> }
        => "Ask the author a question. Provide a short list of choices or [] for free text.";
    Bash { command: String }
        => "Request approval for one sandboxed shell command. It cannot write to the project or use the network. Linux commands have isolated temporary files. Use Prism tools for reading documents, editing, building, diagnostics and exporting.";
}

pub(super) fn permits(allowed: &[String], name: &str) -> bool {
    allowed.is_empty() || allowed.iter().any(|s| s == name)
}

pub(super) fn list(allowed: &[String], responses: bool, plan: bool) -> Vec<Value> {
    let items = definitions().into_iter().filter(|(name,_,_)| permits(allowed,name) && (!cfg!(target_os = "windows") || *name != "Bash")).map(|(name, description, parameters)| {
        let mut function = json!({"name":name,"description":description,"parameters":parameters,"strict":true});
        if responses {
            function["type"] = json!("function");
            function
        } else {
            json!({"type":"function","function":function})
        }
    }).collect::<Vec<_>>();
    if plan && !items.is_empty() {
        vec![
            json!({"type":"namespace","name":"prism","description":"Read and edit the author's local LaTeX project in Prism.","tools":items}),
        ]
    } else {
        items
    }
}

impl Tool {
    pub fn affects_build(&self) -> bool {
        use project::Kind;
        let path = match self {
            Self::Edit(e) => &e.file_path,
            Self::Write(w) => &w.file_path,
            _ => return false,
        };
        matches!(
            Kind::from_name(path),
            Some(Kind::Tex | Kind::Bib | Kind::Style)
        ) || matches!(
            path.rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "tikz" | "csv" | "tsv"
        )
    }

    pub fn concurrent(&self) -> bool {
        matches!(self, Self::Read(_) | Self::Glob(_) | Self::Grep(_))
    }

    pub fn label(&self) -> String {
        match self {
            Self::Read(r) => {
                if let Some(range) = &r.pages {
                    format!("{} · pages {range}", r.file_path)
                } else {
                    r.file_path.clone()
                }
            }
            Self::Edit(e) => e.file_path.clone(),
            Self::Write(w) => w.file_path.clone(),
            Self::ExportPDF(e) => e.file_path.clone(),
            Self::Glob(g) => g.pattern.clone(),
            Self::Grep(g) => g.pattern.clone(),
            _ => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemas_match_dispatch_and_tool_restrictions() -> Result<()> {
        let schemas = list(&[], true, false);
        let names = schemas
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        let expected = if cfg!(target_os = "windows") {
            vec![
                "Read",
                "Write",
                "Edit",
                "Glob",
                "Grep",
                "Compile",
                "ReadCompileErrors",
                "ExportPDF",
                "AskUserQuestion",
            ]
        } else {
            vec![
                "Read",
                "Write",
                "Edit",
                "Glob",
                "Grep",
                "Compile",
                "ReadCompileErrors",
                "ExportPDF",
                "AskUserQuestion",
                "Bash",
            ]
        };
        assert_eq!(names, expected);
        for t in &schemas {
            let params = &t["parameters"];
            assert_eq!(params["type"], "object");
            assert_eq!(params["additionalProperties"], false);
            assert!(params.get("$schema").is_none());
            let fields = params["properties"].as_object().unwrap();
            let required = params["required"].as_array().unwrap();
            assert_eq!(fields.len(), required.len());
            for (name, field) in fields {
                assert!(required.contains(&json!(name)));
                assert!(field.get("format").is_none());
            }
        }
        let edit = &schemas[2]["parameters"]["properties"];
        assert_eq!(edit["replace_all"]["type"], json!(["boolean", "null"]));
        let args = r#"{"file_path":"a.tex","old_string":"one","new_string":"two"}"#;
        let Tool::Edit(e) = Tool::parse("Edit", args, &[])? else {
            unreachable!()
        };
        assert_eq!(e.replace_all, None);
        assert!(Tool::parse("Edit", args, &["Read".into()]).is_err());
        assert!(Tool::parse("Unknown", "{}", &[]).is_err());
        assert!(Tool::parse("Compile", r#"{"command":"foo"}"#, &[]).is_err());
        assert!(
            Tool::parse(
                "Write",
                r#"{"file_path":"x.tex","content":"a","extra":true}"#,
                &[]
            )
            .is_err()
        );
        let scoped = list(&["Read".into(), "Grep".into()], false, false);
        assert_eq!(scoped.len(), 2);
        assert_eq!(scoped[1]["function"]["name"], "Grep");
        assert!(list(&["Unsupported".into()], true, true).is_empty());
        Ok(())
    }
}
