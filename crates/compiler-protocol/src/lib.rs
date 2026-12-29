//! One request per worker. The app owns the temporary output directory and
//! publishes files only after verifying the worker exit and source revision.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const VERSION: &str = "Prism compiler 2";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompilerEngine {
    #[default]
    Tectonic,
    PdfLatex,
    LuaLatex,
}

impl CompilerEngine {
    pub const ALL: [Self; 3] = [Self::Tectonic, Self::PdfLatex, Self::LuaLatex];
    pub fn label(self) -> &'static str {
        match self {
            Self::Tectonic => "Tectonic (XeTeX)",
            Self::PdfLatex => "pdfLaTeX (ReTeX)",
            Self::LuaLatex => "LuaLaTeX (ReTeX)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Full,
    Draft,
    Formula,
    /// Full build of a private snapshot. Collect fresh references and the
    /// inputs read by TeX, without publishing a workspace preview.
    Preflight,
    /// Check the extracted archive, including a supplied .bbl if present.
    Submission,
}

impl Mode {
    pub fn publishing(self) -> bool {
        matches!(self, Self::Preflight | Self::Submission)
    }

    pub fn synctex(self) -> bool {
        matches!(self, Self::Full | Self::Preflight)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CompileRequest {
    pub engine: CompilerEngine,
    pub mode: Mode,
    pub root: PathBuf,
    pub input: PathBuf,
    pub output: PathBuf,
    pub cache: PathBuf,
    pub downloads: bool,
}

/// Give the child an empty tool search path and a private home. In
/// particular, never inherit TeX trees, shell options or service tokens.
pub fn worker(path: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(path);
    command
        .env_clear()
        .env("LANG", "en_US.UTF-8")
        .env("PATH", path.with_file_name("no-external-tools"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
        for key in ["SYSTEMROOT", "WINDIR"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
    }
    command
}

impl CompileRequest {
    pub fn configure(&self, command: &mut std::process::Command) {
        command
            .current_dir(&self.output)
            .env("TECTONIC_CACHE_DIR", &self.cache)
            .env("RETEX_CACHE", self.cache.join("retex"))
            .env("TEXMFHOME", self.cache.join("prism-texmf"))
            .env("RETEX_OFFLINE", if self.downloads { "0" } else { "1" });
        for key in [
            "TMPDIR",
            "TMP",
            "TEMP",
            "HOME",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
        ] {
            command.env(key, &self.output);
        }
    }
}
