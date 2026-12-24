//! Updates from GitHub: reads which release is the newest, and replaces this program with it.

use std::fmt::{self, Display, Formatter};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail, ensure};
use minisign_verify::{PublicKey, Signature};
use serde_json::Value;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_sys::core::w;

pub const REPOSITORY: &str = "https://github.com/aymanprocessor/AS-OCR-Tools";
/// GitHub sends this address to the file of the newest release.
const LATEST: &str =
    "https://github.com/aymanprocessor/AS-OCR-Tools/releases/latest/download/latest.json";
/// Belongs to the secret key that signs the releases. Changing it cuts off installed programs.
const PUBLIC_KEY: &str = "RWTd15rgEglHn0Bd9xQ5g5bokmvW0/5PPJLj6fwyVZvjOcDdV5cnfeHv";

const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Far more than the program needs.
const MAX_SIZE: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Version([u32; 3]);

impl Version {
    /// The version of this program.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| part.parse().ok());
        let version = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Self(version))
    }
}

impl Display for Version {
    fn fmt(&self, formatter: &mut Formatter) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(formatter, "{major}.{minor}.{patch}")
    }
}

/// A release that is newer than this program.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub version: Version,
    url: String,
    signature: String,
}

impl Update {
    /// The page that says what is new.
    pub fn page(&self) -> String {
        format!("{REPOSITORY}/releases/tag/v{}", self.version)
    }
}

/// Asks GitHub for the newest release. `None` means that this program is up to date.
pub fn check() -> Result<Option<Update>> {
    check_at(LATEST, Version::current())
}

fn check_at(url: &str, current: Version) -> Result<Option<Update>> {
    let latest: Value = agent(CHECK_TIMEOUT)
        .get(url)
        .call()
        .context("could not ask GitHub for the newest version")?
        .body_mut()
        .read_json()
        .context("could not read the answer from GitHub")?;
    let text = |name: &str| {
        latest[name]
            .as_str()
            .with_context(|| format!("the answer from GitHub has no {name}"))
    };
    let update = Update {
        version: Version::parse(text("version")?).context("the newest version has no number")?,
        url: text("url")?.to_owned(),
        signature: text("signature")?.to_owned(),
    };
    Ok((update.version > current).then_some(update))
}

/// Replaces the file of this program with `update`. The new version runs from the next start.
///
/// `progress` gets how much is downloaded, from 0 to 1.
pub fn install(update: &Update, progress: impl Fn(f32)) -> Result<()> {
    let program = download(update, PUBLIC_KEY, progress)?;
    replace(&program_path()?, &program)
}

/// Downloads the program into memory, so that nothing unchecked is ever on the disk.
fn download(update: &Update, public_key: &str, progress: impl Fn(f32)) -> Result<Vec<u8>> {
    let mut response = agent(DOWNLOAD_TIMEOUT)
        .get(&update.url)
        .call()
        .context("could not download the update")?;
    let size = response.body().content_length();
    let mut program = Vec::new();
    let mut reader = response.body_mut().as_reader().take(MAX_SIZE + 1);
    let mut piece = vec![0; 64 * 1024];
    loop {
        let length = reader
            .read(&mut piece)
            .context("the download of the update stopped")?;
        if length == 0 {
            break;
        }
        program.extend_from_slice(&piece[..length]);
        if let Some(size) = size {
            progress(program.len() as f32 / size.max(1) as f32);
        }
    }
    ensure!(
        program.len() as u64 <= MAX_SIZE,
        "the update is too large to be this program"
    );
    verify(&program, update, public_key).context("the update was not installed")?;
    Ok(program)
}

/// Fails unless the owner of the secret key signed `program` as this version.
fn verify(program: &[u8], update: &Update, public_key: &str) -> Result<()> {
    let key = PublicKey::from_base64(public_key)
        .ok()
        .context("this program has no key to check updates with")?;
    let signature = Signature::decode(&update.signature)
        .ok()
        .context("its signature cannot be read")?;
    if key.verify(program, &signature, false).is_err() {
        bail!("its signature is wrong");
    }
    // Signed too. Otherwise an old release could be offered as a new one.
    ensure!(
        signature.trusted_comment() == format!("AS OCR Tools {}", update.version),
        "its signature belongs to another version"
    );
    Ok(())
}

/// Windows does not let a running program be overwritten, but it can be renamed.
fn replace(path: &Path, program: &[u8]) -> Result<()> {
    let (new, old) = (path.with_extension("new"), old_path(path));
    let failed = || format!("could not replace {}", path.display());
    remove(&old).with_context(failed)?;
    std::fs::write(&new, program).with_context(failed)?;
    std::fs::rename(path, &old).with_context(failed)?;
    if let Err(error) = std::fs::rename(&new, path) {
        std::fs::rename(&old, path)
            .with_context(|| format!("the program is now at {}", old.display()))?;
        return Err(error).with_context(failed);
    }
    Ok(())
}

/// Whether this program may change the files in its folder.
pub fn can_install() -> bool {
    let Ok(path) = program_path() else {
        return false;
    };
    let test = path.with_extension("test");
    std::fs::write(&test, []).is_ok() && std::fs::remove_file(&test).is_ok()
}

/// Deletes the program from before the last update, unless it still runs.
pub fn remove_old() {
    if let Ok(path) = program_path() {
        let _ = remove(&old_path(&path));
    }
}

/// When the file of this program was written. Another time means that it was updated.
pub fn written_at() -> Option<SystemTime> {
    program_path().ok()?.metadata().ok()?.modified().ok()
}

fn program_path() -> Result<PathBuf> {
    std::env::current_exe().context("could not find the path of this program")
}

fn old_path(program: &Path) -> PathBuf {
    program.with_extension("old.exe")
}

fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Opens a page in the browser.
pub fn open_page(url: &str) {
    let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
    // SAFETY: both texts end with a zero and live during the call. The rest may be null.
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            w!("open"),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
}

fn agent(timeout: Duration) -> Agent {
    // The TLS and the certificates of Windows.
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .timeout_global(Some(timeout))
        .https_only(!cfg!(test))
        .tls_config(tls)
        .user_agent("as-ocr-tools")
        .build()
        .into()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;

    use serde_json::json;

    use super::*;

    /// This key and signature are only for the tests. The signed program is `PROGRAM`.
    const TEST_KEY: &str = "RWR0ZXN0a2V5MaClRgf9tt6ck8pGZ/kuqicd0tX5/s/J/QLAKPGY9ZxL";
    const SIGNATURE: &str = "untrusted comment: test\n\
        RUR0ZXN0a2V5McRtEtMbER8sWUIjqxDERi8FxWtVXbL0+E/8COuqQ4Hym38+n3dzDPNyty6NH6oxOgroX9oQPsW7LjZmntmRgw0=\n\
        trusted comment: AS OCR Tools 0.2.0\n\
        ztzCJgt7Y5Yzy9kDfUWxIKnktQyYfOkdqslheZ9WNP4La0V6dIPm4LLnl6f62JmA1irUgNCWbCbWRF3FUOncDA==";
    const PROGRAM: &[u8] = b"new program";

    /// Answers one request with `body`, and says that it has `length` bytes.
    fn serve(status: u16, body: &[u8], length: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let body = body.to_vec();
        thread::spawn(move || {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {length}\r\n\r\n");
            reader.get_mut().write_all(head.as_bytes()).unwrap();
            reader.get_mut().write_all(&body).unwrap();
        });
        url
    }

    fn check_answer(status: u16, body: &str) -> Result<Option<Update>> {
        check_at(
            &serve(status, body.as_bytes(), body.len()),
            Version([0, 2, 0]),
        )
    }

    fn update(version: [u32; 3], url: String) -> Update {
        Update {
            version: Version(version),
            url,
            signature: SIGNATURE.to_owned(),
        }
    }

    fn latest(version: &str) -> String {
        json!({ "version": version, "url": "https://x/y.exe", "signature": "s" }).to_string()
    }

    #[test]
    fn public_key_can_be_read() {
        assert!(PublicKey::from_base64(PUBLIC_KEY).is_ok());
    }

    #[test]
    fn only_a_newer_version_is_an_update() {
        for (version, is_update) in [
            ("0.2.0", false),
            ("0.1.9", false),
            ("0.2.1", true),
            ("0.10.0", true),
            ("1.0.0", true),
        ] {
            let found = check_answer(200, &latest(version)).unwrap();
            assert_eq!(found.is_some(), is_update, "{version}");
        }
    }

    #[test]
    fn unusable_answers_are_errors() {
        for body in [
            "",
            "<html>",
            "{}",
            &latest("new"),
            &latest("1.2"),
            &latest("1.2.3.4"),
        ] {
            assert!(check_answer(200, body).is_err(), "{body}");
        }
        assert!(check_answer(404, &latest("9.0.0")).is_err());
    }

    #[test]
    fn signed_program_is_downloaded() {
        let seen = Cell::new(0.0);
        let update = update([0, 2, 0], serve(200, PROGRAM, PROGRAM.len()));
        let program = download(&update, TEST_KEY, |part| seen.set(part)).unwrap();
        assert_eq!(program, PROGRAM);
        assert_eq!(seen.get(), 1.0);
    }

    #[test]
    fn anything_else_is_refused() {
        let error = |version, body: &[u8], length, key| {
            let update = update(version, serve(200, body, length));
            format!("{:#}", download(&update, key, |_| {}).unwrap_err())
        };
        let changed = b"bad program";
        let length = PROGRAM.len();
        assert!(error([0, 2, 0], changed, length, TEST_KEY).contains("signature is wrong"));
        assert!(error([0, 3, 0], PROGRAM, length, TEST_KEY).contains("another version"));
        assert!(error([0, 2, 0], PROGRAM, length + 5, TEST_KEY).contains("stopped"));
        assert!(error([0, 2, 0], PROGRAM, length, "").contains("no key"));
    }

    #[test]
    fn program_is_replaced_or_stays() {
        let folder = std::env::temp_dir().join(format!("ocr-update-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("program.exe");
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();

        std::fs::write(&path, "1").unwrap();
        replace(&path, b"2").unwrap();
        assert_eq!(
            (read(&path), read(&old_path(&path))),
            ("2".into(), "1".into())
        );
        // The file of the update before is replaced too.
        replace(&path, b"3").unwrap();
        assert_eq!(
            (read(&path), read(&old_path(&path))),
            ("3".into(), "2".into())
        );
        // A folder at the place of the new file makes the update fail.
        std::fs::create_dir(path.with_extension("new")).unwrap();
        assert!(replace(&path, b"4").is_err());
        assert_eq!(read(&path), "3");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
