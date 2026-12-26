//! Local client configuration. Previews never materialize a session key.
use super::{ENV, Session};
use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use std::path::Path;

const ARGUMENT: &str = "--mcp";
const MASK: &str = "••••••••";

fn command(exe: &Path) -> Result<&str> {
    exe.to_str()
        .context("Prism needs a UTF-8 executable path for MCP")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Client {
    Codex,
    Claude,
    Cursor,
    VsCode,
    Manual,
}

impl Client {
    pub const ALL: [Self; 5] = [
        Self::Codex,
        Self::Claude,
        Self::Cursor,
        Self::VsCode,
        Self::Manual,
    ];

    fn render(self, exe: &Path, grant: &str) -> Result<String> {
        let mut server = json!({
            "command": command(exe)?,
            "args": [ARGUMENT],
            "env": { (ENV): grant },
        });
        if self == Self::Codex {
            return Ok(toml::to_string(&json!({"mcp_servers":{"prism":server}}))?);
        }
        if matches!(self, Self::Cursor | Self::VsCode) {
            server["type"] = json!("stdio");
        }
        Ok(serde_json::to_string_pretty(
            &json!({"mcpServers":{"prism":server}}),
        )?)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ManualField {
    Command,
    Argument,
    SessionKey,
}

impl ManualField {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Command, "Command"),
        (Self::Argument, "Argument"),
        (Self::SessionKey, ENV),
    ];

    pub fn preview(self) -> Result<String> {
        Ok(match self {
            Self::Command => command(&std::env::current_exe()?)?.to_owned(),
            Self::Argument => ARGUMENT.into(),
            Self::SessionKey => MASK.into(),
        })
    }
}

impl Session {
    pub fn preview_config(&self, client: Client) -> Result<String> {
        client.render(&std::env::current_exe()?, MASK)
    }

    fn grant(&self) -> Result<String> {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        ensure!(self.active(), "Session closed");
        Ok(format!(
            "{}.{}",
            self.port,
            URL_SAFE_NO_PAD.encode(&**self.key)
        ))
    }

    pub fn config(&self, client: Client) -> Result<String> {
        let grant = zeroize::Zeroizing::new(self.grant()?);
        client.render(&std::env::current_exe()?, &grant)
    }

    pub fn copy_field(&self, field: ManualField) -> Result<String> {
        match field {
            ManualField::SessionKey => self.grant(),
            _ => field.preview(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_every_preset() -> Result<()> {
        for path in [
            r#"C:\Program Files\Prism\prism.exe"#,
            "/Users/Minh/Prism \"thử\".app/Contents/MacOS/prism",
        ] {
            for client in Client::ALL {
                let text = client.render(Path::new(path), "test-grant")?;
                let server = if client == Client::Codex {
                    let config: toml::Value = toml::from_str(&text)?;
                    serde_json::to_value(&config["mcp_servers"]["prism"])?
                } else {
                    let config: serde_json::Value = serde_json::from_str(&text)?;
                    config["mcpServers"]["prism"].clone()
                };
                assert_eq!(server["command"], path);
                assert_eq!(server["args"], json!(["--mcp"]));
                assert_eq!(server["env"][ENV], "test-grant");
                if matches!(client, Client::Cursor | Client::VsCode) {
                    assert_eq!(server["type"], "stdio");
                }
            }
        }
        Ok(())
    }
}
