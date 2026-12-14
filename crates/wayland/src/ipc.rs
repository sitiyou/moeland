//! One newline-delimited JSON request per connection, within XDG_RUNTIME_DIR.
use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{FlockOperation, flock};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    time::Duration,
};

fn socket() -> Result<PathBuf> {
    let dir = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR required")?);
    let meta = dir.metadata()?;
    ensure!(
        dir.is_absolute() && meta.is_dir() && meta.mode() & 0o077 == 0,
        "need a private XDG_RUNTIME_DIR"
    );
    Ok(dir.join("moeland.sock"))
}
fn line(stream: &UnixStream, max: u64) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    BufReader::new(stream.take(max)).read_until(b'\n', &mut bytes)?;
    ensure!(
        bytes.last() == Some(&b'\n'),
        "incomplete or oversized IPC message"
    );
    Ok(bytes)
}

pub fn request(args: &[String]) -> Result<Value> {
    let path = socket()?;
    let mut conn = UnixStream::connect(&path).with_context(|| path.display().to_string())?;
    conn.set_read_timeout(Some(Duration::from_secs(30)))?;
    serde_json::to_writer(&mut conn, args)?;
    conn.write_all(b"\n")?;
    let response: Value = serde_json::from_slice(&line(&conn, 16 * 1024 * 1024)?)?;
    if let Some(msg) = response.get("error") {
        bail!("{msg}")
    }
    response
        .get("ok")
        .cloned()
        .context("invalid moeland response")
}

pub struct Server {
    pub listener: UnixListener,
    path: PathBuf,
    inode: u64,
    _lock: File,
}
impl Server {
    pub fn new() -> Result<Self> {
        let path = socket()?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        flock(&lock, FlockOperation::NonBlockingLockExclusive)
            .context("moeland is already running")?;
        if path.try_exists()? {
            ensure!(
                path.symlink_metadata()?.file_type().is_socket(),
                "refusing to replace non-socket"
            );
            fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(&path)?;
        Ok(Self {
            listener,
            inode: path.symlink_metadata()?.ino(),
            path,
            _lock: lock,
        })
    }
    pub fn available(&self) -> Result<()> {
        let a = self
            .path
            .symlink_metadata()
            .context("recovery socket unavailable")?;
        ensure!(
            a.file_type().is_socket() && a.ino() == self.inode,
            "missing IPC recovery entry"
        );
        Ok(())
    }
    pub fn serve(&self, handle: impl FnOnce(Vec<String>) -> Result<Value>) -> Result<()> {
        let (mut stream, _) = self.listener.accept()?;
        stream.set_read_timeout(Some(Duration::from_millis(300)))?;
        stream.set_write_timeout(Some(Duration::from_millis(500)))?;
        let response = match line(&stream, 64 * 1024)
            .and_then(|raw| Ok(serde_json::from_slice(&raw)?))
            .and_then(handle)
        {
            Ok(value) => json!({"ok":value}),
            Err(e) => json!({"error":format!("{e:#}")}),
        };
        let mut bytes = serde_json::to_vec(&response)?;
        bytes.push(b'\n');
        stream.write_all(&bytes)?;
        Ok(())
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Err(error) = self
            .available()
            .and_then(|()| Ok(fs::remove_file(&self.path)?))
        {
            eprintln!("removing socket: {error}")
        }
    }
}
