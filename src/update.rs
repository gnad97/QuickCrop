//! Signed, private GitHub Releases. GitHub CLI owns the credentials.
use crate::lang::t;
use ed25519_dalek::{Signature, VerifyingKey};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const REPO: &str = "github.com/gnad97/QuickCrop";
pub const RELEASE: Option<&str> = option_env!("QUICKCROP_VERSION");
pub const VERSION: &str = match RELEASE {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
const PUBLIC_KEY: &[u8; 32] = include_bytes!("../packaging/update-key.bin");

fn asset() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64" | "x86_64") => Ok("QuickCrop-macos-universal.zip"),
        ("windows", "x86_64") => Ok("QuickCrop-windows-x86_64.exe"),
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

fn gh() -> Result<Command, String> {
    let mut paths: Vec<PathBuf> = Vec::new();
    #[cfg(unix)]
    paths.extend(
        [
            "/opt/homebrew/bin/gh",
            "/usr/local/bin/gh",
            "/usr/bin/gh",
            "/snap/bin/gh",
        ]
        .map(PathBuf::from),
    );
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("ProgramFiles") {
        paths.push(PathBuf::from(root).join("GitHub CLI/gh.exe"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        paths.extend(
            std::env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(if cfg!(windows) { "gh.exe" } else { "gh" })),
        );
    }
    let exe = paths
        .into_iter()
        .find(|path| path.is_file())
        .ok_or(t("Cần cài GitHub CLI", "Install GitHub CLI"))?;
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd.env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null());
    Ok(cmd)
}

fn run(cmd: &mut Command) -> Result<Vec<u8>, String> {
    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(t(
            "Kiểm tra kết nối và gh auth login",
            "Check connection and gh auth login",
        )
        .into());
    }
    Ok(output.stdout)
}

pub fn latest() -> Result<String, String> {
    let raw = run(gh()?.args([
        "release", "view", "-R", REPO, "--json", "tagName", "--jq", ".tagName",
    ]))?;
    let text = String::from_utf8(raw).map_err(|e| e.to_string())?;
    let tag = text
        .trim()
        .strip_prefix('v')
        .filter(|v| version(v).is_some())
        .ok_or("Invalid release version")?;
    Ok(tag.to_string())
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

fn download(dir: &Path, tag: &str) -> Result<PathBuf, String> {
    let name = asset()?;
    let notes = run(gh()?.args([
        "release", "view", tag, "-R", REPO, "--json", "body", "--jq", ".body",
    ]))?;
    let sig =
        signature(&String::from_utf8_lossy(&notes), name).ok_or("Missing release signature")?;
    run(gh()?
        .args([
            "release",
            "download",
            tag,
            "-R",
            REPO,
            "--pattern",
            name,
            "--dir",
        ])
        .arg(dir))?;
    let path = dir.join(name);
    let len = fs::metadata(&path).map_err(|e| e.to_string())?.len();
    if !(1..=128 * 1024 * 1024).contains(&len) {
        return Err("Invalid update size".into());
    }
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    if !verify(PUBLIC_KEY, tag, name, &bytes, &sig) {
        return Err(t("Chữ ký cập nhật không hợp lệ", "Invalid update signature").into());
    }
    Ok(path)
}

pub fn install_newer() -> Result<Option<String>, String> {
    let next = latest()?;
    if version(&next) <= version(VERSION) {
        return Ok(None);
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = download(dir.path(), &format!("v{next}"))?;
    install(&path).map_err(|e| e.to_string())?;
    Ok(Some(next))
}

#[cfg(windows)]
fn install(path: &Path) -> std::io::Result<()> {
    self_replace::self_replace(path)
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

#[cfg(test)]
mod tests {
    use super::*;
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
    #[ignore = "requires authenticated GitHub CLI and a published release"]
    fn verify_latest_without_installing() {
        let dir = tempfile::tempdir().unwrap();
        download(dir.path(), &format!("v{}", latest().unwrap())).unwrap();
    }
}
