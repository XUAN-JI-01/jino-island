//! Build a replacement next to its destination. Never open the destination for a partial write.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(1);

struct Scratch {
    path: PathBuf,
    committed: bool,
}
impl Scratch {
    fn open(target: &Path) -> io::Result<(Self, fs::File)> {
        if target.file_name().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "文件路径需要名称",
            ));
        }
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let suffix = if target
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("part"))
            {
                "tmp"
            } else {
                "part"
            };
            let path = target.with_file_name(format!(
                ".dabai-save-{:x}-{number:x}.{suffix}",
                std::process::id()
            ));
            let opened = fs::File::create_new(&path);
            match opened {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                _ => {
                    return opened.map(|file| {
                        (
                            Self {
                                path,
                                committed: false,
                            },
                            file,
                        )
                    })
                }
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.path);
        }
    }
}
pub(super) fn write_with(
    target: &Path,
    fill: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let (mut stage, mut output) = Scratch::open(target)?;
    let result = fill(&mut output).and_then(|()| output.sync_all());
    drop(output);
    result?;
    replace_file(&stage.path, target)?;
    stage.committed = true;
    Ok(())
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_with(path, |file| file.write_all(bytes))
}

#[cfg(not(windows))]
pub(crate) fn replace_file(source: &Path, target: &Path) -> io::Result<()> {
    fs::rename(source, target)
}

#[cfg(windows)]
pub(crate) fn replace_file(source: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_COPY_ALLOWED, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        },
    };
    let path = |p: &Path| -> io::Result<Vec<u16>> {
        let mut words: Vec<_> = p.as_os_str().encode_wide().collect();
        if words.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "路径含有无效字符",
            ));
        }
        words.push(0);
        Ok(words)
    };
    // The Rust implementation supplies extended-length paths and shares its error handling
    // with non-Windows hosts. On certain mapped volumes Windows needs copy permission.
    let error = match fs::rename(source, target) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    if error.kind() != io::ErrorKind::CrossesDevices {
        return Err(error);
    }
    let a = path(source)?;
    let b = path(target)?;
    unsafe {
        MoveFileExW(
            PCWSTR(a.as_ptr()),
            PCWSTR(b.as_ptr()),
            MOVEFILE_COPY_ALLOWED | MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aborted_partial_writer_leaves_the_previous_bytes_and_no_staging_file() {
        let dir = std::env::temp_dir().join(format!("dabai-write-rollback-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("working");
        fs::write(&target, b"last full version").unwrap();
        let fail = write_with(&target, |out| {
            out.write_all(b"partial")?;
            Err(io::Error::other("interrupted"))
        });
        assert!(fail.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"last full version");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_file(target).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
