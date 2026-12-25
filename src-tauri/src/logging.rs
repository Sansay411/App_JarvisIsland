use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{fmt, EnvFilter};

pub const MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;

pub fn log_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|dir| dir.join("dev.jarvis.desktop").join("logs"))
}

pub fn log_file_path() -> Option<PathBuf> {
    log_dir().map(|dir| dir.join("jarvis.log"))
}

pub fn init(mic_probe: bool) -> WorkerGuard {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,jarvis_lib=debug"));
    let file = log_dir().and_then(|dir| {
        std::fs::create_dir_all(&dir).ok()?;
        let name = if mic_probe {
            "mic-probe.log"
        } else {
            "jarvis.log"
        };
        RotatingFile::open(dir.join(name), MAX_LOG_BYTES).ok()
    });
    let output: Box<dyn Write + Send> = match file {
        Some(file) => Box::new(file),
        None => Box::new(io::stderr()),
    };
    let (writer, guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
        .buffered_lines_limit(1024)
        .finish(output);
    fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(writer)
        .init();
    guard
}

struct RotatingFile {
    path: PathBuf,
    file: Option<File>,
    len: u64,
    limit: u64,
}

impl RotatingFile {
    fn open(path: PathBuf, limit: u64) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let len = file.metadata()?.len();
        Ok(Self {
            path,
            file: Some(file),
            len,
            limit,
        })
    }

    fn reopen(&mut self) -> io::Result<()> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.len = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.len > 0 && self.len.saturating_add(buf.len() as u64) > self.limit {
            drop(self.file.take());
            let _ = std::fs::rename(&self.path, self.path.with_extension("log.1"));
        }
        if self.file.is_none() {
            self.reopen()?;
        }
        let written = self.file.as_mut().unwrap().write(buf)?;
        self.len += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), Write::flush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_existing_logs_and_keeps_only_the_previous_file() {
        let dir = std::env::temp_dir().join(format!("jarvis-log-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("jarvis.log");
        std::fs::write(&path, b"first\n").unwrap();
        {
            let mut writer = RotatingFile::open(path.clone(), 8).unwrap();
            writer.write_all(b"second\n").unwrap();
            assert_eq!(
                std::fs::read(path.with_extension("log.1")).unwrap(),
                b"first\n"
            );
            writer.write_all(b"third\n").unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"third\n");
        assert_eq!(
            std::fs::read(path.with_extension("log.1")).unwrap(),
            b"second\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
