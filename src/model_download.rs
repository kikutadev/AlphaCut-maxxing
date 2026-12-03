//! Unauthenticated, SHA-256-verified download of the default BEN3 ONNX model
//! and its required license sidecar files.

use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};

use crate::engine::{env_non_empty, user_data_dir};

/// Pinned unauthenticated Hugging Face URL for the selected-head BEN3 1024px model.
pub const DEFAULT_MODEL_URL: &str = "https://huggingface.co/StudioYebisu-ship-it/AlphaCut-maxxing-ONNX/resolve/40fdb4e3df970f7edf83adb0ad105c4ecadfed3d/ben3-1024.onnx";

/// Expected lowercase hex SHA-256 digest of `DEFAULT_MODEL_URL`.
pub const DEFAULT_MODEL_SHA256: &str =
    "1ea0c63b0fbf289023351825e7dae32a29a6b1ecbbb0f5bb70c4464974d1d490";

/// Expected byte size of `DEFAULT_MODEL_URL`.
pub const DEFAULT_MODEL_BYTES: u64 = 431_652_737;

const BEN3_MIT_LICENSE: &str = include_str!("../licenses/BEN3-MIT.txt");
const DINOV3_LICENSE: &str = include_str!("../licenses/DINOv3.md");
const STALE_PARTIAL_MAX_AGE: Duration = Duration::from_secs(600);
static NEXT_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Options controlling cancellation and Windows console visibility during download.
#[derive(Clone, Copy, Debug, Default)]
pub struct DownloadOptions<'a> {
    /// Optional cooperative cancellation flag polled during download.
    pub cancel: Option<&'a AtomicBool>,
    /// Hide the child curl console window on Windows (appropriate for GUI callers).
    pub hide_console: bool,
}

/// Current stage of a default model download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadPhase {
    Downloading,
    Verifying,
}

/// Progress snapshot emitted while downloading and verifying the default model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    /// Active phase of the transfer.
    pub phase: DownloadPhase,
    /// Bytes written to disk so far, clamped to `total_bytes`.
    pub downloaded_bytes: u64,
    /// Expected total byte count of the model file.
    pub total_bytes: u64,
}

impl DownloadProgress {
    /// Returns completion in `0.0..=1.0`.
    pub fn fraction(self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.downloaded_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
    }
}

/// Returns the per-user destination path where automatic downloads store `ben3-1024.onnx`.
pub fn default_download_model_path() -> Result<PathBuf> {
    Ok(user_data_dir()?.join("model").join("ben3-1024.onnx"))
}

/// Returns `true` when an explicit `--model`, Settings override, or model environment
/// variable (`ALPHACUT_MODEL` or `BEN3_MODEL`) is configured.
pub fn has_custom_model_override(config_model: Option<&Path>) -> bool {
    config_model.is_some()
        || env_non_empty("ALPHACUT_MODEL").is_some()
        || env_non_empty("BEN3_MODEL").is_some()
}

/// Returns `Ok(true)` when `path` is a regular file matching `DEFAULT_MODEL_BYTES`
/// and `DEFAULT_MODEL_SHA256`, or `Ok(false)` when absent or mismatched.
pub fn verify_expected_model_file(path: &Path) -> Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    verify_expected_model(path)
}

/// Downloads `DEFAULT_MODEL_URL` into `dest` (or `default_download_model_path()` when
/// `None`), verifies the exact byte size and SHA-256 digest, commits without clobbering,
/// and stages `BEN3-MIT.txt` and `DINOv3.md` in the same folder.
pub fn download_default_model<F>(dest: Option<&Path>, on_progress: F) -> Result<PathBuf>
where
    F: FnMut(DownloadProgress),
{
    download_default_model_with_options(dest, DownloadOptions::default(), on_progress)
}

/// Downloads `DEFAULT_MODEL_URL` with explicit cancellation and console options.
pub fn download_default_model_with_options<F>(
    dest: Option<&Path>,
    options: DownloadOptions<'_>,
    mut on_progress: F,
) -> Result<PathBuf>
where
    F: FnMut(DownloadProgress),
{
    let target = match dest {
        Some(path) => path.to_path_buf(),
        None => default_download_model_path()?,
    };
    let parent = match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };

    if target.exists() {
        ensure!(
            target.is_file(),
            "Download destination {} exists and is not a regular file",
            target.display()
        );
        if verify_expected_model(&target)? {
            ensure_license_sidecars(parent)?;
            on_progress(DownloadProgress {
                phase: DownloadPhase::Downloading,
                downloaded_bytes: DEFAULT_MODEL_BYTES,
                total_bytes: DEFAULT_MODEL_BYTES,
            });
            return Ok(target);
        }
        bail!(
            "File already exists at {} with an unexpected size or SHA-256 checksum; remove or rename it first",
            target.display()
        );
    }

    ensure!(
        !options
            .cancel
            .is_some_and(|flag| flag.load(Ordering::Relaxed)),
        "Model download canceled."
    );

    fs::create_dir_all(parent)
        .with_context(|| format!("Cannot create model directory {}", parent.display()))?;

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("ben3-1024.onnx");
    cleanup_stale_partial_downloads(parent, file_name);

    let (partial_path, mut guard) = create_exclusive_partial_file(parent, file_name)?;

    on_progress(DownloadProgress {
        phase: DownloadPhase::Downloading,
        downloaded_bytes: 0,
        total_bytes: DEFAULT_MODEL_BYTES,
    });

    run_curl_download(DEFAULT_MODEL_URL, &partial_path, options, |bytes| {
        on_progress(DownloadProgress {
            phase: DownloadPhase::Downloading,
            downloaded_bytes: bytes.min(DEFAULT_MODEL_BYTES),
            total_bytes: DEFAULT_MODEL_BYTES,
        });
    })?;

    on_progress(DownloadProgress {
        phase: DownloadPhase::Verifying,
        downloaded_bytes: DEFAULT_MODEL_BYTES,
        total_bytes: DEFAULT_MODEL_BYTES,
    });

    let actual_len = fs::metadata(&partial_path)
        .with_context(|| format!("Downloaded file missing at {}", partial_path.display()))?
        .len();
    ensure!(
        actual_len == DEFAULT_MODEL_BYTES,
        "Downloaded model size mismatch (expected {} bytes, got {} bytes)",
        DEFAULT_MODEL_BYTES,
        actual_len
    );

    let actual_sha = sha256_file_hex(&partial_path)?;
    ensure!(
        actual_sha == DEFAULT_MODEL_SHA256,
        "Downloaded model SHA-256 mismatch (expected {}, got {})",
        DEFAULT_MODEL_SHA256,
        actual_sha
    );

    OpenOptions::new()
        .read(true)
        .write(true)
        .open(&partial_path)
        .and_then(|file| file.sync_all())
        .with_context(|| format!("Cannot flush downloaded file {}", partial_path.display()))?;

    ensure_license_sidecars(parent)?;

    match commit_partial_noclobber(&partial_path, &target) {
        Ok(()) => {
            let _ = fs::remove_file(&partial_path);
            guard.disarm();
            Ok(target)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if verify_expected_model(&target)? {
                return Ok(target);
            }
            bail!(
                "File already exists at {} with an unexpected size or SHA-256 checksum; remove or rename it first",
                target.display()
            );
        }
        Err(error) => Err(error).with_context(|| {
            format!(
                "Cannot commit verified model {} to {}",
                partial_path.display(),
                target.display()
            )
        }),
    }
}

fn verify_expected_model(path: &Path) -> Result<bool> {
    let meta = fs::metadata(path)
        .with_context(|| format!("Cannot inspect model file {}", path.display()))?;
    if meta.len() != DEFAULT_MODEL_BYTES {
        return Ok(false);
    }
    Ok(sha256_file_hex(path)? == DEFAULT_MODEL_SHA256)
}

fn cleanup_stale_partial_downloads(dir: &Path, file_name: &str) {
    let prefix = format!(".{file_name}.");
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with(&prefix) || !name.ends_with(".download") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_stale = meta
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > STALE_PARTIAL_MAX_AGE);
        if is_stale {
            let _ = fs::remove_file(path);
        }
    }
}

fn create_exclusive_partial_file(
    parent: &Path,
    file_name: &str,
) -> Result<(PathBuf, PartialFileGuard)> {
    let pid = std::process::id();
    for _ in 0..16 {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = NEXT_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.{pid}.{stamp}.{seq}.download"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                drop(file);
                return Ok((candidate.clone(), PartialFileGuard::new(candidate)));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "Cannot stage temporary download file {}",
                        candidate.display()
                    )
                });
            }
        }
    }
    bail!(
        "Cannot allocate unique temporary download path in {}",
        parent.display()
    );
}

fn commit_partial_noclobber(partial: &Path, target: &Path) -> io::Result<()> {
    match fs::hard_link(partial, target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            if target.exists() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "destination already exists",
                ));
            }
            fs::rename(partial, target)
        }
        Err(error) => Err(error),
    }
}

fn curl_executable() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(root) = env::var_os("SystemRoot") {
            let system_curl = PathBuf::from(root).join("System32").join("curl.exe");
            if system_curl.is_file() {
                return system_curl;
            }
        }
        let default_curl = PathBuf::from(r"C:\Windows\System32\curl.exe");
        if default_curl.is_file() {
            return default_curl;
        }
        PathBuf::from("curl.exe")
    }
    #[cfg(target_os = "macos")]
    {
        let system_curl = PathBuf::from("/usr/bin/curl");
        if system_curl.is_file() {
            return system_curl;
        }
        PathBuf::from("curl")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        PathBuf::from("curl")
    }
}

struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn run_curl_download<F>(
    url: &str,
    dest: &Path,
    options: DownloadOptions<'_>,
    mut on_bytes: F,
) -> Result<()>
where
    F: FnMut(u64),
{
    let mut command = Command::new(curl_executable());
    command
        .arg("--disable")
        .arg("--fail")
        .arg("--location")
        .arg("--silent")
        .arg("--show-error")
        .arg("--proto")
        .arg("=https")
        .arg("--proto-redir")
        .arg("=https")
        .arg("--connect-timeout")
        .arg("30")
        .arg("--speed-limit")
        .arg("10240")
        .arg("--speed-time")
        .arg("60")
        .arg("--max-filesize")
        .arg(DEFAULT_MODEL_BYTES.to_string())
        .arg("--retry")
        .arg("3")
        .arg("--retry-delay")
        .arg("2")
        .arg("--output")
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    if options.hide_console {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = options.hide_console;

    let mut child = command.spawn().context(
        "Failed to launch curl for model download; verify curl is available on this system",
    )?;
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = pipe.read_to_string(&mut buf);
            buf
        })
    });
    let mut child_guard = ChildGuard(Some(child));
    let mut last_bytes = 0u64;

    loop {
        if options
            .cancel
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            bail!("Model download canceled.");
        }

        let current = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        if current > DEFAULT_MODEL_BYTES {
            bail!(
                "Downloaded model exceeded expected {} bytes ({current} bytes received)",
                DEFAULT_MODEL_BYTES
            );
        }
        if current > last_bytes {
            last_bytes = current;
            on_bytes(current);
        }

        let child_ref = child_guard.0.as_mut().context("Missing curl handle")?;
        if let Some(status) = child_ref.try_wait().context("Failed waiting for curl")? {
            child_guard.disarm();
            let final_bytes = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
            if final_bytes > last_bytes {
                on_bytes(final_bytes.min(DEFAULT_MODEL_BYTES));
            }
            if status.success() {
                if let Some(handle) = stderr_handle {
                    let _ = handle.join();
                }
                return Ok(());
            }
            let err_buf = stderr_handle
                .and_then(|handle| handle.join().ok())
                .unwrap_or_default();
            let detail = err_buf.trim();
            if detail.is_empty() {
                bail!("Model download from {url} failed with {status}");
            }
            bail!("Model download from {url} failed ({detail})");
        }

        thread::sleep(Duration::from_millis(120));
    }
}

fn ensure_license_sidecars(dir: &Path) -> Result<()> {
    write_sidecar(&dir.join("BEN3-MIT.txt"), BEN3_MIT_LICENSE)?;
    write_sidecar(&dir.join("DINOv3.md"), DINOV3_LICENSE)?;
    Ok(())
}

fn write_sidecar(path: &Path, contents: &str) -> Result<()> {
    if path.is_file() && fs::read_to_string(path).ok().as_deref() == Some(contents) {
        return Ok(());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = NEXT_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("license");
    let parent = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let tmp = parent.join(format!(".{name}.{}.{stamp}.{seq}.tmp", std::process::id()));
    let mut guard = PartialFileGuard::new(tmp.clone());
    {
        let mut file = File::create(&tmp)
            .with_context(|| format!("Cannot stage license notice {}", tmp.display()))?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
        .with_context(|| format!("Cannot write license notice {}", path.display()))?;
    guard.disarm();
    Ok(())
}

/// Removes a temporary download file on drop unless `disarm` was called.
struct PartialFileGuard {
    path: Option<PathBuf>,
}

impl PartialFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for PartialFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Computes the lowercase hex SHA-256 digest of the file at `path`.
pub fn sha256_file_hex(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .with_context(|| format!("Cannot read {}", path.display()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hasher.finalize_hex())
}

/// Incremental FIPS 180-4 SHA-256 hasher needing zero external crypto crates.
struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_len: u64,
}

impl Sha256 {
    const INIT: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    #[rustfmt::skip]
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5,
        0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
        0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3,
        0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
        0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc,
        0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
        0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
        0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
        0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13,
        0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
        0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3,
        0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
        0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5,
        0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
        0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208,
        0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
    ];

    fn new() -> Self {
        Self {
            state: Self::INIT,
            block: [0u8; 64],
            block_len: 0,
            total_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);

        if self.block_len > 0 {
            let need = 64 - self.block_len;
            let take = need.min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                let block = self.block;
                compress_block(&mut self.state, &block);
                self.block_len = 0;
            }
        }

        while data.len() >= 64 {
            let (chunk, rest) = data.split_at(64);
            let mut block = [0u8; 64];
            block.copy_from_slice(chunk);
            compress_block(&mut self.state, &block);
            data = rest;
        }

        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.block_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bit_len = ((self.total_len as u128) << 3).to_be_bytes();
        self.block[self.block_len] = 0x80;
        self.block_len += 1;
        if self.block_len > 56 {
            self.block[self.block_len..].fill(0);
            let block = self.block;
            compress_block(&mut self.state, &block);
            self.block_len = 0;
        }
        self.block[self.block_len..56].fill(0);
        self.block[56..64].copy_from_slice(&bit_len[8..16]);
        let block = self.block;
        compress_block(&mut self.state, &block);

        let mut digest = [0u8; 32];
        for (slot, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *slot = word.to_be_bytes();
        }
        digest
    }

    fn finalize_hex(self) -> String {
        let digest = self.finalize();
        let mut out = String::with_capacity(64);
        for byte in digest {
            out.push_str(&format!("{byte:02x}"));
        }
        out
    }
}

fn compress_block(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for (slot, &chunk) in w[..16].iter_mut().zip(block.as_chunks::<4>().0) {
        *slot = u32::from_be_bytes(chunk);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for (&k, &wi) in Sha256::K.iter().zip(&w) {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(k)
            .wrapping_add(wi);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    for (dst, add) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *dst = dst.wrapping_add(add);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn hash_hex(input: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(input);
        h.finalize_hex()
    }

    #[test]
    fn sha256_matches_nist_fips_180_4_vectors() {
        assert_eq!(
            hash_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hash_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        let mut streaming = Sha256::new();
        let chunk = [b'a'; 1000];
        for _ in 0..1000 {
            streaming.update(&chunk);
        }
        assert_eq!(
            streaming.finalize_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn sha256_file_reader_matches_known_digest() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sample.bin");
        fs::write(&path, vec![b'a'; 100_000]).unwrap();
        assert_eq!(
            sha256_file_hex(&path).unwrap(),
            hash_hex(&vec![b'a'; 100_000])
        );
    }

    #[test]
    fn partial_file_guard_cleans_up_unless_disarmed() {
        let dir = tempdir().unwrap();
        let temp_drop = dir.path().join("abandoned.download");
        fs::write(&temp_drop, b"partial").unwrap();
        {
            let _guard = PartialFileGuard::new(temp_drop.clone());
        }
        assert!(!temp_drop.exists());

        let temp_keep = dir.path().join("committed.onnx");
        fs::write(&temp_keep, b"complete").unwrap();
        {
            let mut guard = PartialFileGuard::new(temp_keep.clone());
            guard.disarm();
        }
        assert!(temp_keep.is_file());
    }

    #[test]
    fn custom_override_respects_explicit_argument() {
        let explicit = PathBuf::from("custom.onnx");
        assert!(has_custom_model_override(Some(&explicit)));
    }

    #[test]
    fn commit_partial_noclobber_preserves_existing_conflict_file() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("ben3-1024.onnx");
        let partial = dir.path().join(".ben3-1024.onnx.partial");
        fs::write(&target, b"do-not-overwrite").unwrap();
        fs::write(&partial, b"replacement-bytes").unwrap();

        let err = commit_partial_noclobber(&partial, &target).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&target).unwrap(), b"do-not-overwrite");
        assert!(partial.is_file());
    }

    #[test]
    fn download_with_canceled_flag_aborts_before_network_and_preserves_conflict() {
        let dir = tempdir().unwrap();
        let conflict = dir.path().join("existing.onnx");
        fs::write(&conflict, b"existing").unwrap();
        let cancel = AtomicBool::new(true);

        let err = download_default_model_with_options(
            Some(&conflict),
            DownloadOptions {
                cancel: Some(&cancel),
                hide_console: true,
            },
            |_| {},
        )
        .unwrap_err();
        assert!(err.to_string().contains("already exists"));
        assert_eq!(fs::read(&conflict).unwrap(), b"existing");

        let fresh = dir.path().join("fresh.onnx");
        let cancel_err = download_default_model_with_options(
            Some(&fresh),
            DownloadOptions {
                cancel: Some(&cancel),
                hide_console: true,
            },
            |_| {},
        )
        .unwrap_err();
        assert!(cancel_err.to_string().contains("canceled"));
        assert!(!fresh.exists());
    }
}
