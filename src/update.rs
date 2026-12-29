//! On-demand updates from public, signed GitHub Releases.
use crate::lang::t;
use ed25519_dalek::{Signature, VerifyingKey};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const REPO: &str = "gnad97/QuickCrop";
pub const RELEASE: Option<&str> = option_env!("QUICKCROP_VERSION");
pub const VERSION: &str = match RELEASE {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
const PUBLIC_KEY: &[u8; 32] = include_bytes!("../packaging/update-key.bin");

fn asset() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64" | "x86_64") => Ok("QuickCrop-macos-universal.zip"),
        ("windows", "x86_64" | "aarch64") => Ok("QuickCrop-windows.exe"),
        ("linux", "x86_64" | "aarch64") => Ok("QuickCrop-linux.tar.gz"),
        _ => Err("Unsupported update target".into()),
    }
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if n.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(out)
}

fn fetch(url: &str, limit: u64, seconds: u64) -> Result<Vec<u8>, ureq::Error> {
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .user_agent(concat!("QuickCrop/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(std::time::Duration::from_secs(seconds)))
        .build()
        .new_agent();
    agent
        .get(url)
        .call()?
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
}

fn network_error(err: ureq::Error) -> String {
    eprintln!("Update: {err}");
    t(
        "Không tải được bản cập nhật. Hãy thử lại sau.",
        "Unable to download the update. Try again later.",
    )
    .into()
}

fn latest() -> Result<Option<(String, String)>, String> {
    let raw = match fetch(
        &format!("https://api.github.com/repos/{REPO}/releases/latest"),
        2 * 1024 * 1024,
        20,
    ) {
        Ok(raw) => raw,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(network_error(e)),
    };
    parse_release(&raw).map(Some)
}

fn parse_release(raw: &[u8]) -> Result<(String, String), String> {
    let release: serde_json::Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let tag = release["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix('v'))
        .filter(|v| version(v).is_some())
        .ok_or("Invalid release version")?;
    Ok((
        tag.to_owned(),
        release["body"].as_str().unwrap_or_default().to_owned(),
    ))
}

fn verify(key: &[u8; 32], tag: &str, name: &str, bytes: &[u8], signature: &[u8]) -> bool {
    let (Ok(key), Ok(sig)) = (
        VerifyingKey::from_bytes(key),
        Signature::from_slice(signature),
    ) else {
        return false;
    };
    let mut msg = format!("{tag}\n{name}\n").into_bytes();
    msg.extend_from_slice(bytes);
    key.verify_strict(&msg, &sig).is_ok()
}

// The release body carries signatures so each platform has one download.
// Treat all metadata as untrusted until the signed tag, name and bytes match.
fn signature(notes: &str, name: &str) -> Option<[u8; 64]> {
    let prefix = format!("<!-- quickcrop-ed25519 {name} ");
    let value = notes
        .lines()
        .find_map(|line| line.strip_prefix(&prefix)?.strip_suffix(" -->"))?;
    if value.len() != 128 || !value.is_ascii() {
        return None;
    }
    let mut sig = [0; 64];
    for (byte, pair) in sig.iter_mut().zip(value.as_bytes().as_chunks::<2>().0) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(sig)
}

fn download(dir: &Path, tag: &str, notes: &str) -> Result<PathBuf, String> {
    let name = asset()?;
    let sig = signature(notes, name).ok_or("Missing release signature")?;
    let bytes = fetch(
        &format!("https://github.com/{REPO}/releases/download/{tag}/{name}"),
        128 * 1024 * 1024,
        180,
    )
    .map_err(network_error)?;
    let path = dir.join(name);
    if !verify(PUBLIC_KEY, tag, name, &bytes, &sig) {
        return Err(t("Chữ ký cập nhật không hợp lệ", "Invalid update signature").into());
    }
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn install_newer() -> Result<Option<String>, String> {
    let Some((next, notes)) = latest()? else {
        return Ok(None);
    };
    if version(&next) <= version(VERSION) {
        return Ok(None);
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = download(dir.path(), &format!("v{next}"), &notes)?;
    install(&path).map_err(|e| e.to_string())?;
    Ok(Some(next))
}

#[cfg(windows)]
fn install(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let dir = tempfile::tempdir()?;
    let mut target = std::ffi::OsString::from("/D=");
    target.push(dir.path());
    // NSIS requires /D= to be the final, unquoted argument.
    let status = Command::new(path)
        .args(["/S", "/EXTRACT"])
        .raw_arg(target)
        .creation_flags(0x08000000)
        .status()?;
    let exe = dir.path().join("QuickCrop.exe");
    if !status.success() || !exe.is_file() || fs::metadata(&exe)?.len() == 0 {
        return Err(std::io::Error::other("Invalid QuickCrop installer"));
    }
    self_replace::self_replace(exe)
}

#[cfg(target_os = "linux")]
fn install(path: &Path) -> std::io::Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    let status = Command::new("/usr/bin/tar")
        .env_remove("TAR_OPTIONS")
        .arg("-xzOf")
        .arg(path)
        .arg(format!("{}/quickcrop", std::env::consts::ARCH))
        .stdout(file.reopen()?)
        .status()?;
    if !status.success() || file.as_file().metadata()?.len() == 0 {
        return Err(std::io::Error::other("Invalid QuickCrop archive"));
    }
    self_replace::self_replace(file.path())
}

#[cfg(target_os = "macos")]
fn install(path: &Path) -> std::io::Result<()> {
    use std::{ffi::CString, io, os::unix::ffi::OsStrExt};
    let exe = std::env::current_exe()?.canonicalize()?;
    let bundle = exe
        .ancestors()
        .nth(3)
        .filter(|p| {
            p.extension().is_some_and(|s| s == "app") && p.join("Contents/MacOS/quickcrop") == exe
        })
        .ok_or_else(|| io::Error::other("Run QuickCrop from its app bundle"))?;
    let dir = tempfile::tempdir_in(
        bundle
            .parent()
            .ok_or_else(|| io::Error::other("Missing parent"))?,
    )?;
    let new = dir.path().join("QuickCrop.app");
    if !Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(path)
        .arg(dir.path())
        .status()?
        .success()
        || !new.join("Contents/MacOS/quickcrop").is_file()
        || !Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&new)
            .status()?
            .success()
    {
        return Err(io::Error::other("Invalid QuickCrop.app"));
    }
    let from = CString::new(new.as_os_str().as_bytes())?;
    let to = CString::new(bundle.as_os_str().as_bytes())?;
    // SAFETY: both paths are live, NUL-terminated strings on the same filesystem.
    // Swap atomically so failure leaves the current installation intact.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// Keep the pipe open until process teardown, so the replacement can wait
// for hotkeys and the single-instance handle to be released.
pub fn restart(exe: &Path) -> std::io::Result<()> {
    let mut child = Command::new(exe)
        .arg("--after-update")
        .stdin(Stdio::piped())
        .spawn()?;
    std::mem::forget(child.stdin.take());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a local macOS package built by bundle-macos.sh"]
    fn swap_disposable_bundle() {
        // Run the installer only from a private copy of the test executable.
        let name = "update::tests::swap_disposable_bundle";
        let package = std::env::current_dir()
            .unwrap()
            .join("dist/install-test/QuickCrop-macos-universal.zip");
        if std::env::var_os("QC_TEST_BUNDLE_CHILD").is_some() {
            let exe = std::env::current_exe().unwrap();
            assert!(exe.ends_with("Fixture.app/Contents/MacOS/quickcrop"));
            let invalid = tempfile::NamedTempFile::new().unwrap();
            assert!(install(invalid.path()).is_err());
            assert!(exe.exists());
            install(&package).unwrap();
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let exe = root.path().join("Fixture.app/Contents/MacOS/quickcrop");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let child = Command::new(&exe)
            .args(["--exact", name, "--ignored"])
            .env("QC_TEST_BUNDLE_CHILD", "1")
            .status()
            .unwrap();
        assert!(child.success());
        let out = Command::new(&exe).arg("--version").output().unwrap();
        assert!(out.status.success());
        assert!(out.stdout.starts_with(b"QuickCrop "));
    }
    #[test]
    fn release_metadata() {
        assert_eq!(
            parse_release(br#"{"tag_name":"v1.2.3","body":"line\nnotes"}"#).unwrap(),
            ("1.2.3".into(), "line\nnotes".into())
        );
        assert!(parse_release(br#"{"tag_name":"v1.2.3/other"}"#).is_err());
    }
    #[test]
    #[ignore = "uses public network"]
    fn public_metadata() {
        latest().unwrap();
    }
    #[test]
    fn numeric_versions_only() {
        assert!(version("0.1.10") > version("0.1.9"));
        for invalid in ["0.1", "0.1.1-beta", "../1", "v1.0.0", "0.1.02", "0.1.2.3"] {
            assert_eq!(version(invalid), None);
        }
    }
    #[test]
    fn signature_in_notes_is_specific_to_the_package() {
        let note = format!(
            "Notes\r\n<!-- quickcrop-ed25519 app.exe {} -->\r\n",
            "af".repeat(64)
        );
        assert_eq!(signature(&note, "app.exe"), Some([0xaf; 64]));
        assert_eq!(signature(&note, "app.zip"), None);
        assert_eq!(signature(&note.replace("af", "0z"), "app.exe"), None);
        assert_eq!(signature(&note.replace("af", "a"), "app.exe"), None);
    }
    #[test]
    fn signature_binds_release_target_and_payload() {
        use ed25519_dalek::{Signer, SigningKey};
        let key = SigningKey::from_bytes(&[7; 32]);
        let sig = key.sign(b"v1.2.3\nlinux\npackage").to_bytes();
        let pk = key.verifying_key().to_bytes();
        assert!(verify(&pk, "v1.2.3", "linux", b"package", &sig));
        assert!(!verify(&pk, "v1.2.4", "linux", b"package", &sig));
        assert!(!verify(&pk, "v1.2.3", "windows", b"package", &sig));
        assert!(!verify(&pk, "v1.2.3", "linux", b"changed", &sig));
        assert!(!verify(PUBLIC_KEY, "v1.2.3", "linux", b"package", &sig));
    }
    #[test]
    #[ignore = "requires network and a signed public release"]
    fn verify_latest_without_installing() {
        let dir = tempfile::tempdir().unwrap();
        let (next, notes) = latest().unwrap().unwrap();
        download(dir.path(), &format!("v{next}"), &notes).unwrap();
    }
}
