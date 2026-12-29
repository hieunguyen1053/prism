use super::*;
use crate::project;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    time::Duration,
};

const PAPER: &str =
    "\\documentclass{article}\n\\begin{document}\nOriginal text.\n\\end{document}\n";
const MODERN: &str = "2026-07-28";

fn project() -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("main.tex"), PAPER)?;
    Ok(dir)
}

fn open(root: &Path) -> Result<(Session, String)> {
    let (session, _) = Session::open(
        root,
        &project::scan(root)?,
        "main.tex",
        Default::default(),
        &Default::default(),
    )?;
    let config: Value = serde_json::from_str(&session.config(super::Client::Manual)?)?;
    let grant = config["mcpServers"]["prism"]["env"][ENV]
        .as_str()
        .unwrap()
        .to_owned();
    Ok((session, grant))
}

#[test]
fn only_copied_configuration_contains_the_live_grant() -> Result<()> {
    let dir = project()?;
    let (session, grant) = open(dir.path())?;
    for client in super::Client::ALL {
        let preview = session.preview_config(client)?;
        assert!(preview.contains("••••••••") && !preview.contains(&grant));
        assert!(session.config(client)?.contains(&grant));
    }
    Ok(())
}

#[test]
fn manual_fields_match_the_json_and_mask_the_key_until_copy() -> Result<()> {
    let dir = project()?;
    let (session, grant) = open(dir.path())?;
    let config: Value = serde_json::from_str(&session.config(super::Client::Manual)?)?;
    let server = &config["mcpServers"]["prism"];
    for (field, value) in [
        (ManualField::Command, &server["command"]),
        (ManualField::Argument, &server["args"][0]),
        (ManualField::SessionKey, &server["env"][ENV]),
    ] {
        let preview = field.preview()?;
        assert!(!preview.contains(&grant));
        assert!(session.copy_field(field)? == value.as_str().unwrap());
        if field == ManualField::SessionKey {
            assert_eq!(preview, "••••••••");
        } else {
            assert_eq!(preview, *value);
        }
    }
    session.service.stop.cancel();
    assert!(session.copy_field(ManualField::SessionKey).is_err());
    assert!(session.config(super::Client::Manual).is_err());
    Ok(())
}

// The loopback fixtures only need small, newline-delimited JSON-RPC replies.
const MAX_REPLY_BYTES: usize = 1024 * 1024;

fn read_reply(reader: impl BufRead) -> Result<Value> {
    let mut frame = Vec::new();
    reader
        .take((MAX_REPLY_BYTES + 1) as u64)
        .read_until(b'\n', &mut frame)?;
    ensure!(frame.len() <= MAX_REPLY_BYTES, "Oversized MCP reply");
    ensure!(frame.last() == Some(&b'\n'), "Incomplete MCP reply");
    let reply: Value = serde_json::from_slice(&frame)?;
    ensure!(
        reply["jsonrpc"] == "2.0" && reply["id"] == 1,
        "Unexpected MCP reply"
    );
    Ok(reply)
}

#[test]
fn replies_must_fit_one_complete_frame() -> Result<()> {
    let reply = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n";
    let mut frame = vec![b' '; MAX_REPLY_BYTES - reply.len()];
    frame.extend_from_slice(reply);
    assert_eq!(read_reply(frame.as_slice())?["result"], json!({}));
    frame.insert(0, b' ');
    assert!(read_reply(frame.as_slice()).is_err());

    // Stop reading even when the peer never sends a newline.
    frame.fill(b' ');
    frame.extend_from_slice(reply);
    let mut stream = frame.as_slice();
    assert!(read_reply(&mut stream).is_err());
    assert_eq!(stream, reply);

    assert!(read_reply(&reply[..reply.len() - 1]).is_err());
    assert!(read_reply(&b"{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n"[..]).is_err());
    Ok(())
}

struct Client(BufReader<TcpStream>);
impl Client {
    fn connect(grant: &str) -> Result<Self> {
        let socket = transport::connect(grant)?;
        socket.set_read_timeout(Some(Duration::from_secs(10)))?;
        Ok(Self(BufReader::new(socket)))
    }
    fn send(&mut self, req: Value) -> Result<()> {
        writeln!(self.0.get_mut(), "{req}")?;
        Ok(())
    }
    fn recv(&mut self) -> Result<Value> {
        read_reply(&mut self.0)
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.send(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))?;
        self.recv()
    }
    fn init(&mut self) -> Result<()> {
        let out=self.request("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tests","version":"1"}}))?;
        assert_eq!(out["result"]["protocolVersion"], "2025-11-25");
        self.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
    }
    fn tool(&mut self, name: &str, args: Value) -> Result<Value> {
        let out = self.request("tools/call", json!({"name":name,"arguments":args}))?;
        ensure!(out["result"]["isError"] == false, "Tool failed: {out}");
        Ok(serde_json::from_str(
            out["result"]["content"][0]["text"].as_str().unwrap(),
        )?)
    }
}

#[test]
fn authenticated_loopback_supports_both_protocols_and_revokes_live_access() -> Result<()> {
    let dir = project()?;
    let (session, grant) = open(dir.path())?;
    let bad = format!("{}.{}", session.port, URL_SAFE_NO_PAD.encode([0u8; 32]));
    assert!(transport::connect(&bad).is_err());
    let mut client = Client::connect(&grant)?;
    assert!(
        client
            .request("tools/list", json!({}))?
            .get("error")
            .is_some()
    );
    let meta = json!({"io.modelcontextprotocol/protocolVersion":MODERN,"io.modelcontextprotocol/clientCapabilities":{}});
    let info = client.request("server/discover", json!({"_meta":meta}))?;
    assert_eq!(info["result"]["supportedVersions"][0], MODERN);
    assert_eq!(info["result"]["cacheScope"], "private");
    let out = client.request("tools/list", json!({"_meta":meta}))?;
    assert_eq!(out["result"]["resultType"], "complete");
    assert_eq!(out["result"]["tools"].as_array().unwrap().len(), 4);
    let out = client.request("tools/call", json!({"_meta":meta,"name":"list_sources"}))?;
    assert!(
        out["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("main.tex")
    );
    assert_eq!(
        client.request(
            "tools/list",
            json!({"_meta":{"io.modelcontextprotocol/protocolVersion":"unknown"}})
        )?["error"]["code"],
        -32022
    );
    drop(client);
    let mut client = Client::connect(&grant)?;
    client.init()?;
    assert_eq!(
        client.tool("read_source", json!({"path":"main.tex"}))?["text"],
        PAPER
    );
    assert_eq!(client.tool("compile", json!({}))?["success"], true);
    assert!(!dir.path().join("main.pdf").exists());
    drop(session);
    assert!(client.recv().is_err());
    assert!(transport::connect(&grant).is_err());
    Ok(())
}

#[test]
fn private_paths_links_and_files_added_after_grant_are_unavailable() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    let private = [
        ".prism/history.git/record.tex",
        ".git/notes.tex",
        ".credentials/notes.tex",
        "private/data.tex",
        "credentials.tex",
        "keys.pem",
        "token.txt",
        "client.env",
        "attachments/paper.tex",
        "AGENTS.md",
        "local.db",
    ];
    for name in private {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, "hidden")?;
    }
    fs::write(root.join("unexpected.tex"), "api_key = hidden")?;
    fs::hard_link(root.join("keys.pem"), root.join("link.tex"))?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join(".git"), root.join("alias"))?;
    let (_session, grant) = open(root)?;
    let mut client = Client::connect(&grant)?;
    client.init()?;
    fs::write(root.join("added.tex"), "hidden")?;
    fs::write(root.join("main.tex"), "new saved text")?;
    assert_eq!(
        client.tool("list_sources", json!({}))?["sources"],
        json!(["main.tex"])
    );
    assert_eq!(
        client.tool("read_source", json!({"path":"main.tex"}))?["text"],
        PAPER
    );
    for path in private.into_iter().chain([
        "alias/notes.tex",
        "unexpected.tex",
        "link.tex",
        "added.tex",
        "../parent.tex",
        "/etc/example.tex",
        r"C:\outside.tex",
        r"..\outside.tex",
        "main.tex:other",
        "./main.tex",
    ]) {
        let out = client.request(
            "tools/call",
            json!({"name":"read_source","arguments":{"path":path}}),
        )?;
        assert_eq!(out["result"]["isError"], true, "{path}");
        assert!(!out.to_string().contains("hidden"));
    }
    for name in ["Write", "Bash", "unknown"] {
        assert_eq!(
            client.request("tools/call", json!({"name":name,"arguments":{}}))?["error"]["code"],
            -32602
        );
    }
    Ok(())
}

#[test]
fn proposals_need_explicit_review_and_exact_versions() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    let file = root.join("main.tex");
    let (session, grant) = open(root)?;
    let mut client = Client::connect(&grant)?;
    client.init()?;
    let read = client.tool("read_source", json!({"path":"main.tex"}))?;
    let mut args = json!({"path":"main.tex","revision":"stale","old_text":"Original text.","new_text":"Updated text."});
    assert!(client.tool("propose_edit", args.clone()).is_err());
    args["revision"] = read["revision"].clone();
    let mut review = Review::default();
    for decision in [false, true] {
        assert_eq!(
            client.tool("propose_edit", args.clone())?["status"],
            "pending_review"
        );
        assert!(client.tool("propose_edit", args.clone()).is_err());
        assert_eq!(fs::read_to_string(&file)?, PAPER);
        let offer = session.offer().unwrap();
        session.decide(&offer, decision, root, &mut review)?;
        if !decision {
            assert!(review.is_empty());
        }
    }
    assert_eq!(
        fs::read_to_string(&file)?,
        PAPER.replace("Original", "Updated")
    );
    review.resolve(root, "main.tex", None, false)?;
    assert_eq!(fs::read_to_string(&file)?, PAPER);
    client.tool("propose_edit", args)?;
    let offer = session.offer().unwrap();
    fs::write(&file, "independent edit")?;
    assert!(session.decide(&offer, true, root, &mut review).is_err());
    assert_eq!(fs::read_to_string(&file)?, "independent edit");
    drop(session);
    assert_eq!(fs::read_to_string(&file)?, "independent edit");
    Ok(())
}

#[test]
fn offline_diagnostics_preserve_locations_without_raw_logs_or_private_data() -> Result<()> {
    let dir = project()?;
    let root = dir.path();
    fs::write(
        root.join("main.tex"),
        PAPER.replace("Original text.", r"\invalidtestcommand{unshared-data}"),
    )?;
    fs::write(root.join("main.pdf"), b"existing PDF")?;
    let (_session, grant) = open(root)?;
    let mut client = Client::connect(&grant)?;
    client.init()?;
    let out = client.tool("compile", json!({}))?;
    assert_eq!(out["success"], false);
    assert!(
        out["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["file"] == "main.tex" && d["line"] == 3 && d["severity"] == "error"),
        "{out}"
    );
    assert!(!out.to_string().contains("unshared-data"));
    assert!(
        !out.to_string()
            .contains(&root.to_string_lossy().to_string())
    );
    assert_eq!(fs::read(root.join("main.pdf"))?, b"existing PDF");
    Ok(())
}

#[test]
fn linked_zotero_sources_can_be_read_but_not_proposed_for_edit() -> Result<()> {
    use crate::zotero::{Library, Link};
    let dir = project()?;
    let root = dir.path();
    let bib = "@book{example,title={Example}}";
    fs::write(root.join("refs.bib"), bib)?;
    let mut scope = Scope::capture(root, &project::scan(root)?, "main.tex", &Default::default())?;
    let version = scope::revision(bib);
    scope.proposal("refs.bib", &version, "Example", "Updated")?;
    scope.links.0.insert(
        "refs.bib".into(),
        Link::new("42".into(), Library::personal("42"), bib),
    );
    assert_eq!(scope.source("refs.bib")?, bib);
    assert!(
        scope
            .proposal("refs.bib", &version, "Example", "Updated")
            .unwrap_err()
            .to_string()
            .contains("Zotero")
    );
    Ok(())
}

#[test]
fn offline_diagnostics_use_the_snapshot_engine_and_filtered_main() -> Result<()> {
    use crate::compiler::{CompilerEngine, Options};
    let dir = project()?;
    let root = dir.path();
    let mut options = Options {
        engine: CompilerEngine::LuaLatex,
        main: Some("second.tex".into()),
        ..Default::default()
    };
    fs::write(
        root.join("second.tex"),
        PAPER.replace("Original text.", r"\directlua{tex.sprint('Prism')}"),
    )?;
    fs::create_dir(root.join("attachments"))?;
    fs::write(root.join("attachments/private.tex"), PAPER)?;
    let inventory = project::scan(root)?;
    let session = Scope::capture(root, &inventory, "main.tex", &options)?;
    options.engine = CompilerEngine::Tectonic;
    options.main = Some("attachments/private.tex".into());
    assert!(Scope::capture(root, &inventory, "main.tex", &options).is_err());
    let result = session.diagnostics(&false.into())?;
    assert_eq!(result["main"], "second.tex");
    assert_eq!(result["success"], true, "{result}");
    assert!(!root.join("second.pdf").exists());
    Ok(())
}
