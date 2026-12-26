use super::*;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

struct Request {
    line: String,
    headers: String,
    body: String,
}

// Each API instance uses its own loopback server. Tests never modify shared
// credentials, process environment or production GitHub endpoints.
fn server(replies: Vec<(u16, Value)>) -> Result<(Api, thread::JoinHandle<Vec<Request>>)> {
    let socket = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", socket.local_addr()?);
    let api = Api {
        client: net::client()?,
        web: url.clone(),
        rest: url,
    };
    let server = thread::spawn(move || {
        let mut requests = vec![];
        for (status, response) in replies {
            let (mut stream, _) = socket.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut read = BufReader::new(&stream);
            let mut line = String::new();
            read.read_line(&mut line).unwrap();
            let mut headers = String::new();
            while read.read_line(&mut headers).unwrap() > 0 && !headers.ends_with("\r\n\r\n") {}
            let headers = headers.to_ascii_lowercase();
            let length = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .map_or(0, |size| size.parse::<usize>().unwrap());
            let mut data = vec![0; length];
            read.read_exact(&mut data).unwrap();
            requests.push(Request {
                line,
                headers,
                body: String::from_utf8(data).unwrap(),
            });
            let json = response.to_string();
            write!(stream, "HTTP/1.1 {status} Reply\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{json}", json.len()).unwrap();
        }
        requests
    });
    Ok((api, server))
}

fn device_code() -> Value {
    json!({"device_code":"secret_grant", "user_code":"TEST-ABCD", "verification_uri":VERIFY,
           "expires_in":900, "interval":5})
}

fn account(id: u64) -> Result<Account> {
    Authorization {
        account: Account {
            id,
            login: "writer".into(),
        },
        token: Zeroizing::new("mock-authorized-token".into()),
    }
    .save()
}

#[test]
fn device_flow_waits_for_consent_and_persists_only_identity_in_settings() -> Result<()> {
    let (api, server) = server(vec![
        (200, device_code()),
        (200, json!({"error":"authorization_pending"})),
        (200, json!({"error":"slow_down"})),
        (
            200,
            json!({"access_token":"test-token-value", "token_type":"bearer"}),
        ),
        (200, json!({"id":48251, "login":"editor"})),
    ])?;
    let mut device = api.begin("PublicClient123".into())?;
    assert_eq!(device.code, "TEST-ABCD");
    assert_eq!(device.interval, Duration::from_secs(5));
    assert!(device.poll()?.is_none());
    assert!(device.poll()?.is_none());
    assert_eq!(device.interval, Duration::from_secs(10));
    let auth = device.poll()?.unwrap();
    assert!(auth.account.token().is_err());
    let user = auth.save()?;
    assert_eq!(user.token()?.as_str(), "test-token-value");
    assert_eq!(
        serde_json::to_value(&user)?,
        json!({"id":48251,"login":"editor"})
    );
    user.disconnect()?;
    assert!(user.token().is_err());
    let calls = server.join().unwrap();
    assert!(calls[0].line.starts_with("POST /login/device/code "));
    assert!(calls[0].body.contains("scope=repo+read%3Aorg"));
    for call in &calls[1..4] {
        assert!(call.line.starts_with("POST /login/oauth/access_token "));
        assert!(call.body.contains("device_code=secret_grant"));
        assert!(call.body.contains("client_id=PublicClient123"));
        assert!(!call.body.contains("client_secret"));
    }
    assert!(calls[4].line.starts_with("GET /user "));
    assert!(
        calls[4]
            .headers
            .contains("authorization: bearer test-token-value")
    );
    Ok(())
}

#[test]
fn device_flow_rejects_untrusted_links_denials_and_expired_grants() -> Result<()> {
    let mut invalid = device_code();
    invalid["verification_uri"] = json!("https://example.invalid/login/device");
    let (api, listener) = server(vec![(200, invalid)])?;
    assert!(api.begin("Test".into()).is_err());
    listener.join().unwrap();
    for (error, message) in [("expired_token", "expired"), ("access_denied", "declined")] {
        let (api, listener) = server(vec![(200, device_code()), (200, json!({"error":error}))])?;
        let mut device = api.begin("Client".into())?;
        assert!(device.poll().err().unwrap().to_string().contains(message));
        listener.join().unwrap();
    }
    let (api, listener) = server(vec![(200, device_code())])?;
    let mut device = api.begin("Test".into())?;
    device.expires = Instant::now();
    assert!(device.poll().is_err());
    listener.join().unwrap();
    Ok(())
}

#[test]
fn lists_accessible_projects_across_pages_and_selects_valid_owners() -> Result<()> {
    let user = account(48252)?;
    let first: Vec<Value> = (0..100)
        .map(|i| json!({"full_name":format!("org/r{i}"), "private":false}))
        .collect();
    let (api, listener) = server(vec![
        (200, Value::Array(first)),
        (
            200,
            json!([{"full_name":"org/r3", "private":false},
                    {"full_name":"team/../bad", "private":true},
                    {"full_name":"writer/article", "private":true}]),
        ),
        (200, json!([{"login":"team-1"}, {"login":"../../invalid"}])),
        (401, json!({"error":"not-to-be-displayed"})),
    ])?;
    let projects = api.repositories(&user)?;
    assert_eq!(projects.len(), 101);
    assert_eq!(
        projects.last().unwrap().endpoint()?,
        "https://github.com/writer/article.git"
    );
    assert!(projects.last().unwrap().private);
    assert_eq!(api.owners(&user)?, ["writer", "team-1"]);
    let message = api.repositories(&user).err().unwrap().to_string();
    assert!(message.contains("expired") && !message.contains("not-to-be-displayed"));
    user.disconnect()?;
    let calls = listener.join().unwrap();
    assert!(calls[1].line.contains("/user/repos?per_page=100&page=2"));
    assert!(calls[2].line.contains("/user/orgs?"));
    assert!(calls.iter().all(|r| {
        r.headers
            .contains("authorization: bearer mock-authorized-token")
    }));
    Ok(())
}

#[test]
fn creating_personal_and_organization_repositories_connects_only_origin() -> Result<()> {
    let user = account(48253)?;
    for (owner, private, endpoint) in [
        ("writer", true, "/user/repos"),
        ("team", false, "/orgs/team/repos"),
    ] {
        let (api, listener) = server(vec![(
            201,
            json!({
                "full_name":format!("{owner}/article"), "private":private
            }),
        )])?;
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        std::fs::write(root.join("draft.tex"), "Local work")?;
        if !private {
            local::init(root)?;
        }
        let project = NewRepository {
            owner: owner.into(),
            name: "article".into(),
            description: "Manuscript".into(),
            private,
        };
        assert_eq!(
            api.create(root, &user, &project)?,
            format!("{owner}/article")
        );
        let repo = vcs::repository(root)?;
        assert!(repo.references()?.next().is_none());
        assert_eq!(
            repo.head().err().unwrap().code(),
            git2::ErrorCode::UnbornBranch
        );
        assert!(repo.index()?.is_empty());
        assert_eq!(
            repo.find_remote("origin")?.url().unwrap(),
            format!("https://github.com/{owner}/article.git")
        );
        assert!(
            !std::fs::read_to_string(repo.path().join("config"))?.contains("mock-authorized-token")
        );
        assert!(!root.join(".prism").exists());
        assert!(
            api.create(root, &user, &project)
                .unwrap_err()
                .to_string()
                .contains("already has a remote")
        );
        let calls = listener.join().unwrap();
        assert!(calls[0].line.starts_with(&format!("POST {endpoint} ")));
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].body)?,
            json!({"name":"article","private":private,"description":"Manuscript","auto_init":false})
        );
    }
    user.disconnect()?;
    Ok(())
}

#[test]
fn credentials_are_limited_to_exact_github_https_repositories() {
    assert!(https_repository("https://github.com/owner/repo.git"));
    assert!(https_repository("https://github.com/org-name/paper.draft"));
    for url in [
        "http://github.com/owner/repo",
        "https://github.com.fake.org/owner/repo",
        "https://github.com@other.invalid/owner/repo",
        "git@github.com:owner/repo.git",
        "https://github.com/owner/repo?test=1",
        "https://github.com/a/b/extra",
        "https://github.com/a/../b",
        "https://github.com/owner/.git",
        "https://github.com/owner/%2e%2e",
        "https://github.com:443/owner/repo",
    ] {
        assert!(!https_repository(url), "{url}");
    }
}

#[test]
fn failed_keychain_storage_does_not_fall_back_to_an_unprotected_token() -> Result<()> {
    auth::simulate_keychain_denial(true);
    let failed = account(48255);
    auth::simulate_keychain_denial(false);
    assert!(failed.is_err());
    let missing = Account {
        id: 48255,
        login: "writer".into(),
    };
    assert!(missing.token().is_err());
    assert!(!auth::temporary(&missing.slot()));
    Ok(())
}
