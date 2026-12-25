//! The public transport is newline-delimited MCP stdio. A loopback relay
//! connects this very executable to the authorizing window. Neither process
//! sends its per-session secret on the socket or the command line.
use super::{
    ENV, Service,
    protocol::{self, Connection, Dispatch},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::Sha256;
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream as Socket;
use zeroize::Zeroizing;

const LIMIT: usize = 1024 * 1024;
const AUTH: Duration = Duration::from_secs(3);

fn proof(key: &[u8; 32], role: &[u8], server: &[u8; 32], client: &[u8; 32]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("Fixed HMAC key length");
    mac.update(role);
    mac.update(server);
    mac.update(client);
    mac
}

pub(super) fn connect(grant: &str) -> Result<TcpStream> {
    let (port, raw) = grant.split_once('.').context("Missing session")?;
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port.parse()?);
    let mut key = Zeroizing::new([0u8; 32]);
    ensure!(
        URL_SAFE_NO_PAD.decode_slice(raw, key.as_mut())? == 32,
        "Invalid session"
    );
    let mut socket = TcpStream::connect_timeout(&address.into(), AUTH)?;
    socket.set_read_timeout(Some(AUTH))?;
    socket.set_write_timeout(Some(AUTH))?;
    socket.set_nodelay(true)?;
    let mut server = [0; 32];
    socket.read_exact(&mut server)?;
    let client = rand::random::<[u8; 32]>();
    socket.write_all(&client)?;
    socket.write_all(
        &proof(&key, b"client", &server, &client)
            .finalize()
            .into_bytes(),
    )?;
    let mut tag = [0; 32];
    socket.read_exact(&mut tag)?;
    proof(&key, b"server", &server, &client).verify_slice(&tag)?;
    socket.set_read_timeout(None)?;
    socket.set_write_timeout(None)?;
    Ok(socket)
}

/// Client-launched mode exits before opening storage or initializing GPUI.
pub fn bridge() -> Result<()> {
    let grant = Zeroizing::new(std::env::var(ENV)?);
    let mut socket = connect(&grant)?;
    drop(grant);
    let mut outbound = socket.try_clone()?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut outbound);
        let _ = outbound.shutdown(Shutdown::Write);
    });
    io::copy(&mut socket, &mut io::stdout().lock())?;
    Ok(())
}

async fn authenticate(socket: &mut Socket, key: &[u8; 32]) -> Result<()> {
    let server = rand::random::<[u8; 32]>();
    socket.write_all(&server).await?;
    let mut client = [0; 32];
    let mut tag = [0; 32];
    socket.read_exact(&mut client).await?;
    socket.read_exact(&mut tag).await?;
    proof(key, b"client", &server, &client).verify_slice(&tag)?;
    socket
        .write_all(
            &proof(key, b"server", &server, &client)
                .finalize()
                .into_bytes(),
        )
        .await?;
    Ok(())
}

pub(super) async fn listen(
    listener: std::net::TcpListener,
    key: &[u8; 32],
    service: &Arc<Service>,
) -> Result<()> {
    let listener = tokio::net::TcpListener::from_std(listener)?;
    loop {
        let (mut socket, peer) = listener.accept().await?;
        if !peer.ip().is_loopback()
            || socket.set_nodelay(true).is_err()
            || !matches!(
                tokio::time::timeout(AUTH, authenticate(&mut socket, key)).await,
                Ok(Ok(()))
            )
        {
            continue;
        }
        service.connected.store(true, Ordering::Release);
        service.change();
        let _ = serve(socket, service).await;
        service.connected.store(false, Ordering::Release);
        service.change();
    }
}

// Trigger compiler cancellation when the request, connection or session ends.
struct Running(Arc<AtomicBool>);
impl Drop for Running {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

async fn serve(socket: Socket, service: &Arc<Service>) -> Result<()> {
    let (read, mut write) = socket.into_split();
    let mut read = BufReader::new(read);
    let mut client = Connection::default();
    let mut line = Vec::new();
    let mut active: HashMap<String, Running> = HashMap::new();
    let mut jobs = tokio::task::JoinSet::<(String, Value)>::new();
    loop {
        let mut input = (&mut read).take((LIMIT + 1 - line.len()) as u64);
        let answer = tokio::select! {
            bytes=input.read_until(b'\n',&mut line)=>{
                if bytes?==0 {return Ok(())}
                ensure!(line.len()<=LIMIT && line.last()==Some(&b'\n'),"Invalid MCP frame");
                let request=client.dispatch(&line);
                line.clear();
                match request {
                    Dispatch::Reply(v)=>v,
                    Dispatch::Silent=>continue,
                    Dispatch::Cancel(id)=>{
                        if let Some(job)=active.get(&id.to_string()) {job.0.store(true,Ordering::Release);}
                        continue;
                    }
                    Dispatch::Call{id,params,modern}=>{
                        let key=id.to_string();
                        if active.contains_key(&key) {
                            protocol::error(&id,-32600,"Request ID in use")
                        } else if jobs.len()>=4 {
                            protocol::error(&id,-32603,"Busy. Retry when a tool finishes.")
                        } else {
                            let flag=Arc::new(AtomicBool::new(false));
                            active.insert(key.clone(),Running(flag.clone()));
                            let service=service.clone();
                            jobs.spawn_blocking(move ||{
                                let value=protocol::call(&service,&id,&params,modern,&flag);
                                (key,value)
                            });
                            continue;
                        }
                    }
                }
            },
            finished=jobs.join_next(), if !jobs.is_empty()=>{
                let (key,reply)=finished.context("Missing MCP job")??;
                let Some(job)=active.remove(&key) else {continue};
                if job.0.load(Ordering::Acquire){continue}
                reply
            }
        };
        ensure!(!service.stop.is_cancelled(), "Session closed");
        let mut data = serde_json::to_vec(&answer)?;
        data.push(b'\n');
        tokio::time::timeout(Duration::from_secs(15), write.write_all(&data)).await??;
    }
}
