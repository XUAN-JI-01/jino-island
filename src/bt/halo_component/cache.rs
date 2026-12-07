use crate::updates::{self, Package};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    pub size: u64,
    pub hash: String,
}
impl Receipt {
    pub(super) fn package(self, url: String) -> Option<Package> {
        let valid = (1..=96 * 1024 * 1024).contains(&self.size)
            && self.hash.len() == 64
            && self.hash.bytes().all(|b| b.is_ascii_hexdigit());
        valid.then(|| Package {
            size: self.size,
            hash: self.hash.to_ascii_lowercase(),
            url,
        })
    }
}
fn binary(dir: &Path, p: &Package) -> PathBuf {
    dir.join(format!("daozai-halo-{}.exe", p.hash))
}
fn verified_file(dir: &Path, p: &Package, cancel: &AtomicBool) -> Option<PathBuf> {
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    let path = binary(dir, p);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() || meta.len() != p.size {
        return None;
    }
    updates::transfer(
        &mut File::open(&path).ok()?,
        &mut io::sink(),
        p,
        cancel,
        |_| {},
    )
    .ok()?;
    Some(path)
}
pub(super) fn verified(dir: &Path, cancel: &AtomicBool) -> Option<PathBuf> {
    let raw = File::open(dir.join("component.json")).ok()?;
    let mut bytes = Vec::new();
    raw.take(1025).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 1024 {
        return None;
    }
    let p = serde_json::from_slice::<Receipt>(&bytes)
        .ok()?
        .package(String::new())?;
    verified_file(dir, &p, cancel)
}
pub(super) struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub(super) enum Prepared {
    Known(PathBuf),
    New { temp: Scratch, product: Package },
}
impl Prepared {
    pub(super) fn commit(self, dir: &Path) -> Result<PathBuf, String> {
        match self {
            Self::Known(path) => Ok(path),
            Self::New { temp, product } => {
                let path = binary(dir, &product);
                crate::model::replace_file(&temp.0, &path).map_err(|_| "无法安装电量组件")?;
                let receipt = Receipt {
                    size: product.size,
                    hash: product.hash,
                };
                let bytes = serde_json::to_vec(&receipt).map_err(|_| "无法保存组件版本")?;
                crate::model::atomic_write(&dir.join("component.json"), &bytes)
                    .map_err(|_| "无法保存组件版本")?;
                Ok(path)
            }
        }
    }
}
pub(super) fn stage(
    dir: &Path,
    cancel: &AtomicBool,
    product: Package,
    mut input: impl Read,
) -> Result<Prepared, String> {
    if verified(dir, cancel).as_ref() == Some(&binary(dir, &product)) {
        return Ok(Prepared::Known(binary(dir, &product)));
    }
    if cancel.load(Ordering::Acquire) {
        return Err("已取消下载".into());
    }
    fs::create_dir_all(dir).map_err(|_| "无法创建电量组件目录")?;
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let path = dir.join(format!(
        ".capsule-device-{}-{}.part",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| "无法创建临时组件文件")?;
    let temp = Scratch(path);
    updates::transfer(&mut input, &mut output, &product, cancel, |_| {})
        .map_err(|_| "电量组件下载不完整或校验失败")?;
    output.sync_all().map_err(|_| "无法保存电量组件")?;
    Ok(Prepared::New { temp, product })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_matching_receipts_are_committed_and_invalid_assets_are_removed() {
        let dir = std::env::temp_dir().join(format!("capsule-cache-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cancelled = AtomicBool::new(false);
        let data = b"synthetic testing bytes".as_slice();
        let sha = ring::digest::digest(&ring::digest::SHA256, data)
            .as_ref()
            .iter()
            .map(|c| format!("{c:02x}"))
            .collect::<String>();
        let package = || Package {
            url: String::new(),
            hash: sha.clone(),
            size: data.len() as u64,
        };
        assert!(stage(&dir, &cancelled, package(), &b"bad bytes"[..]).is_err());
        let path = stage(&dir, &cancelled, package(), data)
            .unwrap()
            .commit(&dir)
            .unwrap();
        assert_eq!(verified(&dir, &cancelled), Some(path.clone()));
        fs::write(&path, data.iter().map(|c| c ^ 128).collect::<Vec<_>>()).unwrap();
        assert!(verified(&dir, &cancelled).is_none());
        fs::remove_file(&path).unwrap();
        fs::remove_file(dir.join("component.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
