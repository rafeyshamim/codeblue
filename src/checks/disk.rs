//! Disk space and inodes of one folder's file system, like `df`.

use std::{ffi::CString, io, mem::MaybeUninit};

use anyhow::{Context, Result};

use super::Measured;
use crate::output::format::bytes;

pub fn measure(path: &str) -> Measured {
    let stats = statvfs(path).with_context(|| format!("could not check {path}"))?;
    // The C types differ between 32 and 64 bit systems.
    #[allow(clippy::unnecessary_cast)]
    let (block, blocks, free, available, files, files_free) = (
        stats.f_frsize as u64,
        stats.f_blocks as u64,
        stats.f_bfree as u64,
        stats.f_bavail as u64,
        stats.f_files as u64,
        stats.f_ffree as u64,
    );
    let used = blocks.saturating_sub(free);
    // Like `df`: space reserved for root does not count as available.
    let space = percent(used, available).context("this file system has no size")?;
    let text = format!("{} free", bytes(available.saturating_mul(block)));
    // Some file systems (btrfs) have no fixed number of inodes and report 0.
    match percent(files.saturating_sub(files_free), files_free) {
        Some(inodes) if inodes > space => Ok((inodes, format!("inodes (files); {text}"))),
        _ => Ok((space, text)),
    }
}

fn percent(used: u64, free: u64) -> Option<f64> {
    let total = used.saturating_add(free);
    (total > 0).then_some(used as f64 * 100.0 / total as f64)
}

fn statvfs(path: &str) -> Result<libc::statvfs> {
    let path = CString::new(path)?;
    let mut stats = MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: `path` ends with a zero byte and `stats` is large enough.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: the call succeeded, so `stats` is filled in.
    Ok(unsafe { stats.assume_init() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_like_df() {
        assert_eq!(percent(75, 25), Some(75.0));
        assert_eq!(percent(0, 0), None);
    }

    #[test]
    fn missing_folder_is_an_error() {
        let error = format!("{:#}", measure("/does/not/exist").unwrap_err());
        assert!(error.starts_with("could not check /does/not/exist: No such file"), "{error}");
    }
}
