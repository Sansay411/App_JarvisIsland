use crate::error::{AppError, AppResult};
use std::os::unix::fs::PermissionsExt;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicI32, Ordering},
};
use tokio::process::Command;

pub(crate) struct Job(AtomicI32);

impl Job {
    pub(crate) fn new() -> AppResult<Self> {
        Ok(Self(AtomicI32::new(0)))
    }

    pub(crate) fn contain(&self, child: &tokio::process::Child) -> AppResult<()> {
        let pid = child
            .id()
            .ok_or_else(|| AppError::platform("Процесс завершился при запуске"))?;
        self.0.store(pid as i32, Ordering::Relaxed);
        Ok(())
    }

    pub(super) fn kill(&self) {
        let pid = self.0.load(Ordering::Relaxed);
        if pid > 0 {
            unsafe {
                libc::killpg(pid, libc::SIGKILL);
            }
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.kill();
    }
}

pub(super) fn configure_command(cmd: &mut Command) {
    cmd.process_group(0);
}

pub fn which(name: &str) -> Option<PathBuf> {
    fn executable(p: &Path) -> bool {
        p.is_file()
            && p.metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    if name.contains('/') {
        let p = PathBuf::from(name);
        return executable(&p).then_some(p);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| executable(p))
}
