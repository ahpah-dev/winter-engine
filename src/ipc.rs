//! Lightweight pure-Rust TCP JSON IPC between Winter Studio and `winter mcp` / `winter tool`.
use crate::physics::ConsoleEntry;
use crate::scene::Project;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StudioLockInfo {
    pub port: u16,
    pub project_dir: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConsoleEntryDto {
    pub level: String,
    pub time: f32,
    pub message: String,
}

impl From<&ConsoleEntry> for ConsoleEntryDto {
    fn from(c: &ConsoleEntry) -> Self {
        Self {
            level: c.level.clone(),
            time: c.time,
            message: c.message.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    GetState,
    SetProject { project: Project, note: String },
    Play,
    Stop,
    Step { steps: u32, dt: f32 },
    ClearConsole,
    Screenshot { target: String, out_path: Option<String> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IpcResponse {
    pub ok: bool,
    pub message: String,
    pub project: Option<Project>,
    pub project_dir: Option<String>,
    pub playing: bool,
    pub sim_time: f32,
    pub console: Vec<ConsoleEntryDto>,
    pub png_base64: Option<String>,
    pub out_path: Option<String>,
}

impl IpcResponse {
    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: msg.into(),
            project: None,
            project_dir: None,
            playing: false,
            sim_time: 0.0,
            console: Vec::new(),
            png_base64: None,
            out_path: None,
        }
    }
}

pub fn lock_file_path() -> PathBuf {
    std::env::temp_dir().join("winter-engine-studio.json")
}

pub struct StudioIpcHandle {
    pub rx: Receiver<(IpcRequest, Sender<IpcResponse>)>,
    pub port: u16,
}

impl Drop for StudioIpcHandle {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(lock_file_path());
    }
}

pub fn start_studio_server(project_dir: &std::path::Path) -> Result<StudioIpcHandle, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("IPC bind failed: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let info = StudioLockInfo {
        port,
        project_dir: project_dir.display().to_string(),
    };
    let lock_json = serde_json::to_string(&info).map_err(|e| e.to_string())?;
    std::fs::write(lock_file_path(), lock_json).map_err(|e| e.to_string())?;

    let (tx, rx) = mpsc::channel::<(IpcRequest, Sender<IpcResponse>)>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let _ = handle_conn(stream, tx);
            });
        }
    });

    Ok(StudioIpcHandle { rx, port })
}

fn handle_conn(mut stream: TcpStream, tx: Sender<(IpcRequest, Sender<IpcResponse>)>) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|e| e.to_string())?;
    let req: IpcRequest = serde_json::from_str(line.trim()).map_err(|e| e.to_string())?;

    let (rtx, rrx) = mpsc::channel();
    tx.send((req, rtx)).map_err(|e| e.to_string())?;
    let resp = rrx
        .recv_timeout(Duration::from_secs(5))
        .unwrap_or_else(|_| IpcResponse::err("Studio UI thread did not respond in time"));
    let json = serde_json::to_string(&resp).map_err(|e| e.to_string())?;
    writeln!(stream, "{json}").map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn read_live_lock() -> Option<StudioLockInfo> {
    let raw = std::fs::read_to_string(lock_file_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn send_live(req: &IpcRequest) -> Option<IpcResponse> {
    let info = read_live_lock()?;
    let mut stream = TcpStream::connect(("127.0.0.1", info.port)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let line = serde_json::to_string(req).ok()?;
    writeln!(stream, "{line}").ok()?;
    stream.flush().ok()?;
    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    reader.read_line(&mut resp_line).ok()?;
    serde_json::from_str(resp_line.trim()).ok()
}

pub fn is_studio_alive() -> bool {
    matches!(send_live(&IpcRequest::Ping), Some(r) if r.ok)
}
