//! คุยระหว่างคำสั่งกับโปรแกรมเบื้องหลัง ผ่าน Unix socket ที่เจ้าของเครื่องเข้าได้คนเดียว ใช้ JSON บรรทัดละข้อความ

use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
};

#[derive(Serialize, Deserialize)]
pub enum Request {
    Pair,
    Join { code: String },
    Status,
    Remove { id: String },
}

#[derive(Serialize, Deserialize)]
pub enum Reply {
    Invite { code: String, seconds: u64 },
    Paired { name: String },
    Status { name: String, port: u16, peers: Vec<PeerStatus> },
    Done,
    Error { message: String },
}

#[derive(Serialize, Deserialize)]
pub struct PeerStatus {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

/// XDG_RUNTIME_DIR เป็นของผู้ใช้คนเดียว (0700) จึงไม่ใช้ /tmp แทนเมื่อไม่มี
fn socket_path() -> Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").context("ไม่พบ XDG_RUNTIME_DIR ให้รันในเซสชันเดสก์ท็อปของคุณ")?;
    Ok(PathBuf::from(dir).join("loma.sock"))
}

pub struct Connection {
    stream: BufReader<UnixStream>,
}

impl Connection {
    pub fn new(stream: UnixStream) -> Self {
        Self { stream: BufReader::new(stream) }
    }

    pub async fn send<T: Serialize>(&mut self, message: &T) -> Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        Ok(self.stream.write_all(&line).await?)
    }

    pub async fn next<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut line = String::new();
        if self.stream.read_line(&mut line).await? == 0 {
            bail!("โปรแกรมเบื้องหลังปิดการเชื่อมต่อ");
        }
        Ok(serde_json::from_str(&line)?)
    }

    /// จบเมื่ออีกฝั่งปิดไป
    pub async fn closed(&mut self) {
        let mut line = String::new();
        while matches!(self.stream.read_line(&mut line).await, Ok(1..)) {
            line.clear();
        }
    }
}

pub struct Replies(Connection);

impl Replies {
    pub async fn next(&mut self) -> Result<Reply> {
        self.0.next().await
    }
}

pub async fn call(request: &Request) -> Result<Replies> {
    let stream = UnixStream::connect(socket_path()?)
        .await
        .context("โปรแกรมเบื้องหลังยังไม่ทำงาน เปิดด้วย loma run หรือ systemctl --user start loma")?;
    let mut connection = Connection::new(stream);
    connection.send(request).await?;
    Ok(Replies(connection))
}

pub struct Listener {
    listener: UnixListener,
    path: PathBuf,
}

impl Listener {
    pub async fn bind() -> Result<Self> {
        let path = socket_path()?;
        if UnixStream::connect(&path).await.is_ok() {
            bail!("Loma ทำงานอยู่แล้ว");
        }
        remove(&path); // socket ค้างจากครั้งก่อนที่ปิดไม่ปกติ
        let listener = UnixListener::bind(&path).with_context(|| format!("เปิด {} ไม่ได้", path.display()))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        Ok(Self { listener, path })
    }

    pub async fn accept(&self) -> std::io::Result<UnixStream> {
        Ok(self.listener.accept().await?.0)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        remove(&self.path);
    }
}

fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}
