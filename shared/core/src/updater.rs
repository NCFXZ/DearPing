use bytes::Bytes;
use http::{header, Method, Request, StatusCode};
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use url::Url;

pub const GITHUB_REPO_OWNER: &str = "NCFXZ";
pub const GITHUB_REPO_NAME: &str = "DearPing";
// One maximum-size GitHub page finds each platform's releases independently of
// the repository-wide Latest designation, within one bounded metadata request.
const GITHUB_RECENT_RELEASES_API: &str =
    "https://api.github.com/repos/NCFXZ/DearPing/releases?per_page=100";
pub const GITHUB_RELEASES_PAGE: &str = "https://github.com/NCFXZ/DearPing/releases/latest";

const MAX_REDIRECTS: usize = 8;
const MAX_METADATA_BYTES: usize = 4 * 1024 * 1024;
const MAX_ASSET_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<GitHubReleaseAsset>,
}

#[derive(Debug, Clone)]
pub struct ReleaseCheckResult {
    pub latest_version: String,
    pub has_update: bool,
    pub release_notes: Option<String>,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
    pub asset_size: Option<u64>,
    asset_digest: Option<String>,
}

impl ReleaseCheckResult {
    fn up_to_date(current_version: &str) -> Self {
        Self {
            latest_version: current_version.to_string(),
            has_update: false,
            release_notes: None,
            release_url: GITHUB_RELEASES_PAGE.to_string(),
            asset_name: None,
            asset_download_url: None,
            asset_size: None,
            asset_digest: None,
        }
    }

    /// A staging file can survive restart. Verify it against the current
    /// release metadata before offering installation again.
    pub fn cached_update(&self, directory: &Path) -> Option<VerifiedUpdate> {
        let name = self.asset_name.as_deref().filter(|name| valid_asset_name(name))?;
        let size = self.asset_size.filter(|size| (1..=MAX_ASSET_BYTES).contains(size))?;
        let digest = self.asset_digest.clone()?;
        let update = VerifiedUpdate { path: directory.join(name), size, digest };
        update.open_for_install(directory).ok()?;
        Some(update)
    }
}

/// Parses a version tag such as `"v0.2.1"`, `"0.2.1"`, or `"0.2"` into `semver::Version`.
pub fn parse_semver(raw: &str) -> Option<semver::Version> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if let Ok(v) = semver::Version::parse(trimmed) {
        return Some(v);
    }
    // Gracefully accept "0.2" as "0.2.0"
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() == 2 {
        let padded = format!("{}.{}.0", parts[0], parts[1]);
        return semver::Version::parse(&padded).ok();
    }
    None
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand.cmp_precedence(&cur).is_gt(),
        _ => false,
    }
}

fn newer_stable_version(current_version: &str, release: &GitHubRelease) -> Option<semver::Version> {
    let candidate = parse_semver(&release.tag_name)?;
    let current = parse_semver(current_version)?;
    (!release.draft && !release.prerelease && candidate.pre.is_empty()
        && candidate.cmp_precedence(&current).is_gt()).then_some(candidate)
}

fn valid_asset_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 180 && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        && !name.starts_with('.') && !name.ends_with('.')
        && !matches!(name.split('.').next().unwrap_or("").to_ascii_uppercase().as_str(), "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9")
}

fn trusted_update_host(url: &Url) -> bool {
    url.scheme() == "https" && url.port_or_known_default() == Some(443) && url.username().is_empty() && url.password().is_none()
        && matches!(url.host_str(), Some("api.github.com" | "github.com" | "release-assets.githubusercontent.com" | "objects.githubusercontent.com"))
}

pub fn is_trusted_release_page(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else { return false; };
    trusted_update_host(&url) && url.host_str() == Some("github.com") &&
        (url.path() == "/NCFXZ/DearPing/releases" || url.path().starts_with("/NCFXZ/DearPing/releases/"))
}

fn release_asset_tag(raw: &str, name: &str) -> Result<String, String> {
    let url = Url::parse(raw).map_err(|_| "Invalid update URL")?;
    let parts: Vec<_> = url.path_segments().ok_or("Invalid update URL")?.collect();
    if !trusted_update_host(&url) || url.host_str() != Some("github.com") || url.query().is_some() || url.fragment().is_some() ||
        parts.len() != 6 || parts[0] != GITHUB_REPO_OWNER || parts[1] != GITHUB_REPO_NAME || parts[2] != "releases" || parts[3] != "download" || parts[5] != name || parse_semver(parts[4]).is_none() {
        return Err("Update must come from this application's GitHub release".into());
    }
    Ok(parts[4].into())
}

fn parse_sha256(raw: &str) -> Option<String> {
    let hash = raw.strip_prefix("sha256:")?;
    (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
}

fn verify_download_integrity(downloaded: u64, expected_size: u64, digest: &[u8], expected_digest: &str) -> Result<(), String> {
    if downloaded != expected_size || hex::encode(digest) != expected_digest { return Err("Update integrity check failed".into()); }
    Ok(())
}

fn windows_asset_arch(name: &str) -> Option<&'static str> {
    if name.contains("x86_64") {
        return Some("x86_64");
    }
    name.split(['_', '-', '.']).find_map(|token| match token {
        "x64" | "amd64" => Some("x86_64"),
        "arm64" | "aarch64" => Some("aarch64"),
        "x86" | "i386" | "i686" => Some("x86"),
        _ => None,
    })
}

/// Windows installs a setup executable directly while the verified handle is held.
pub fn is_windows_setup_asset(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".exe") && (lower.contains("setup") || lower.contains("installer"))
}

/// Selects the best GitHub Release asset for the target platform (`"windows"` or `"macos"`).
pub fn select_platform_asset<'a>(
    assets: &'a [GitHubReleaseAsset],
    platform: &str,
) -> Option<&'a GitHubReleaseAsset> {
    let mut best: Option<(u32, &'a GitHubReleaseAsset)> = None;

    for asset in assets {
        let lower = asset.name.to_ascii_lowercase();
        if lower.ends_with(".sig")
            || lower.ends_with(".sha256")
            || lower.ends_with(".sha512")
            || lower.ends_with(".blockmap")
            || lower.ends_with(".json")
            || lower.ends_with(".txt")
        {
            continue;
        }

        let score = match platform {
            "windows" => {
                if lower.split(['_', '-', '.']).any(|token| matches!(token, "mac" | "macos" | "darwin" | "osx")) {
                    continue;
                }
                let target_arch = if cfg!(windows) { std::env::consts::ARCH } else { "x86_64" };
                let asset_arch = windows_asset_arch(&lower);
                if asset_arch.is_some_and(|arch| arch != target_arch) {
                    continue;
                }
                let exact_arch = u32::from(asset_arch.is_some());
                if is_windows_setup_asset(&lower) {
                    100 + exact_arch
                } else if lower.ends_with(".msi") {
                    90 + exact_arch
                } else if lower.ends_with(".exe")
                    && (lower.contains("dearping") || lower.contains("win"))
                {
                    80 + exact_arch
                } else if lower.ends_with(".exe") {
                    70 + exact_arch
                } else if lower.ends_with(".zip") && lower.contains("win") {
                    50 + exact_arch
                } else {
                    0
                }
            }
            "macos" => {
                if lower.ends_with(".dmg") {
                    100
                } else if lower.ends_with(".app.tar.gz") {
                    90
                } else if lower.ends_with(".pkg") {
                    85
                } else if lower.ends_with(".zip")
                    && (lower.contains("mac") || lower.contains("darwin") || lower.contains("osx"))
                {
                    60
                } else {
                    0
                }
            }
            _ => 0,
        };

        if score > 0 && best.map(|(s, _)| score > s).unwrap_or(true) {
            best = Some((score, asset));
        }
    }

    best.map(|(_, a)| a)
}

pub async fn check_github_latest_release(
    current_version: &str,
    platform: &str,
) -> Result<ReleaseCheckResult, String> {
    let (status, body) = https_get_bytes(
        GITHUB_RECENT_RELEASES_API,
        current_version,
        Some("application/vnd.github+json"),
        Duration::from_secs(15),
    )
    .await?;

    // If the repository has no published releases yet, GitHub returns 404 — treat cleanly as up-to-date.
    if status == StatusCode::NOT_FOUND {
        return Ok(ReleaseCheckResult::up_to_date(current_version));
    }

    if !status.is_success() {
        return Err(format!("GitHub Releases API returned HTTP {}", status.as_u16()));
    }

    let releases: Vec<GitHubRelease> = serde_json::from_slice(&body)
        .map_err(|e| format!("Failed to parse GitHub release metadata: {e}"))?;
    Ok(select_platform_release(releases, current_version, platform))
}

fn select_platform_release(releases: Vec<GitHubRelease>, current_version: &str, platform: &str) -> ReleaseCheckResult {
    let candidates = releases.into_iter().filter_map(|mut release| {
        let version = newer_stable_version(current_version, &release)?;
        // Filter before ranking so a mislabeled link cannot hide a valid installer.
        release.assets.retain(|asset| valid_asset_name(&asset.name)
            && release_asset_tag(&asset.browser_download_url, &asset.name).ok().as_ref() == Some(&release.tag_name));
        if platform == "windows" {
            // A setup without complete metadata cannot be downloaded safely.
            // Leave browser-only Windows assets eligible for manual updates.
            release.assets.retain(|asset| !is_windows_setup_asset(&asset.name)
                || ((1..=MAX_ASSET_BYTES).contains(&asset.size)
                    && asset.digest.as_deref().and_then(parse_sha256).is_some()));
        }
        let asset = select_platform_asset(&release.assets, platform)?;
        let result = ReleaseCheckResult {
            latest_version: version.to_string(),
            has_update: true,
            release_notes: release.body.filter(|b| !b.trim().is_empty()),
            release_url: format!("https://github.com/{GITHUB_REPO_OWNER}/{GITHUB_REPO_NAME}/releases/tag/{}", release.tag_name),
            asset_name: Some(asset.name.clone()),
            asset_download_url: Some(asset.browser_download_url.clone()),
            asset_size: (asset.size > 0).then_some(asset.size),
            asset_digest: asset.digest.as_deref().and_then(parse_sha256),
        };
        Some((version, result))
    });
    candidates.max_by(|(a, _), (b, _)| a.cmp_precedence(b))
        .map(|(_, result)| result)
        .unwrap_or_else(|| ReleaseCheckResult::up_to_date(current_version))
}

#[derive(Clone, Debug)]
pub struct VerifiedUpdate {
    path: PathBuf,
    size: u64,
    digest: String,
}

impl VerifiedUpdate {
    pub fn path(&self) -> &Path { &self.path }

    /// Verify the same bytes again just before calling the platform installer.
    /// Keep the handle open across launch so Windows denies writes and replacement.
    pub fn open_for_install(&self, update_dir: &Path) -> Result<(std::fs::File, PathBuf), String> {
        let directory = update_dir.canonicalize().map_err(|_| "Update directory no longer exists")?;
        let canonical = self.path.canonicalize().map_err(|_| "Update file no longer exists")?;
        if canonical.parent() != Some(directory.as_path()) || canonical.file_name() != self.path.file_name() {
            return Err("Update path is outside the verified download directory".into());
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_SHARE_READ: u32 = 1;
            const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            options.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let mut file = options.open(&canonical).map_err(|e| format!("Could not open verified update: {e}"))?;
        let metadata = file.metadata().map_err(|e| format!("Could not inspect verified update: {e}"))?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err("The verified update must be a regular file".into());
            }
        }
        if !metadata.is_file() || metadata.len() != self.size { return Err("Update integrity check failed".into()); }

        let mut hasher = Sha256::new();
        let mut limit = (&mut file).take(self.size + 1);
        let consumed = std::io::copy(&mut limit, &mut hasher)
            .map_err(|e| format!("Could not verify update before installation: {e}"))?;
        verify_download_integrity(consumed, self.size, &hasher.finalize(), &self.digest)?;
        Ok((file, canonical))
    }
}

pub async fn download_release_asset<F>(
    download_url: &str,
    dest_dir: &Path,
    asset_name: &str,
    current_version: &str,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, Option<u64>),
{
    download_verified_release_asset(download_url, dest_dir, asset_name, current_version, on_progress)
        .await
        .map(|update| update.path)
}

pub async fn download_verified_release_asset<F>(
    download_url: &str,
    dest_dir: &Path,
    asset_name: &str,
    current_version: &str,
    mut on_progress: F,
) -> Result<VerifiedUpdate, String>
where
    F: FnMut(u64, Option<u64>),
{
    if !valid_asset_name(asset_name) { return Err("Invalid release asset filename".into()); }
    let safe_name = asset_name;
    let tag = release_asset_tag(download_url, asset_name)?;
    if !is_newer_version(current_version, &tag) { return Err("Update must be newer than the installed version".into()); }
    // A download is installable only when GitHub metadata binds this exact repository,
    // tag, filename, size and SHA-256. Redirect locations are checked independently.
    let metadata_url = format!("https://api.github.com/repos/{GITHUB_REPO_OWNER}/{GITHUB_REPO_NAME}/releases/tags/{tag}");
    let (metadata_status, metadata) = https_get_bytes(&metadata_url, current_version, Some("application/vnd.github+json"), Duration::from_secs(20)).await?;
    if !metadata_status.is_success() { return Err("Could not verify update metadata".into()); }
    let release: GitHubRelease = serde_json::from_slice(&metadata).map_err(|_| "Invalid update metadata")?;
    if release.tag_name != tag || newer_stable_version(current_version, &release).is_none() {
        return Err("Update metadata does not match a newer published stable release".into());
    }
    let asset = release.assets.iter().find(|a| a.name == safe_name && a.browser_download_url == download_url).ok_or("Update asset is not part of this release")?;
    let expected_digest = asset.digest.as_deref().and_then(parse_sha256).ok_or("Update asset is missing a valid SHA-256 digest")?;
    if asset.size == 0 || asset.size > MAX_ASSET_BYTES { return Err("Update asset size is invalid".into()); }

    tokio::fs::create_dir_all(dest_dir)
        .await
        .map_err(|e| format!("Failed to create update directory: {e}"))?;

    let final_path = dest_dir.join(safe_name);
    let part_path = dest_dir.join(format!("{safe_name}.{}.part", uuid::Uuid::new_v4()));

    let resp = https_get_stream(
        download_url,
        current_version,
        Some("application/octet-stream"),
        Duration::from_secs(20),
    )
    .await?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("Download failed with HTTP {}", status.as_u16()));
    }

    let total_bytes = resp
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    if total_bytes.is_some_and(|n| n != asset.size) { return Err("Update size differs from release metadata".into()); }

    let mut file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&part_path)
        .await
        .map_err(|e| format!("Failed to create temporary update file: {e}"))?;

    let mut body = resp.into_body();
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    let mut hasher = Sha256::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(600);
    on_progress(0, total_bytes);

    let streamed: Result<(), String> = async {
    while let Some(frame_res) = tokio::time::timeout_at(deadline.min(tokio::time::Instant::now() + Duration::from_secs(45)), body.frame())
        .await
        .map_err(|_| "Update download timed out".to_string())?
    {
        let frame = frame_res.map_err(|e| format!("Stream read error: {e}"))?;
        if let Some(chunk) = frame.data_ref() {
            if chunk.len() as u64 > asset.size.saturating_sub(downloaded) { return Err("Update exceeds release size".into()); }
            file.write_all(chunk)
                .await
                .map_err(|e| format!("Disk write error: {e}"))?;
            downloaded += chunk.len() as u64;
            hasher.update(chunk);
            // Throttle progress callbacks (~64KB increments) so UI updates smoothly without flooding IPC.
            if downloaded - last_reported >= 65_536 || total_bytes == Some(downloaded) {
                last_reported = downloaded;
                on_progress(downloaded, total_bytes);
            }
        }
    }
    verify_download_integrity(downloaded, asset.size, &hasher.finalize(), &expected_digest)?;

    file.flush()
        .await
        .map_err(|e| format!("Failed to flush update file: {e}"))?;
    file.sync_all().await.map_err(|e| format!("Failed to sync update file: {e}"))?;
    Ok(())
    }.await;
    drop(file);
    if let Err(error) = streamed { let _ = tokio::fs::remove_file(&part_path).await; return Err(error); }

    finalize_download(&part_path, &final_path).await?;

    on_progress(downloaded, total_bytes.or(Some(downloaded)));
    Ok(VerifiedUpdate { path: final_path, size: asset.size, digest: expected_digest })
}

async fn finalize_download(part_path: &Path, final_path: &Path) -> Result<(), String> {
    // Rename replaces an existing file on Unix and Windows. Never unlink the
    // previous verified download first: a failed rename must leave it usable.
    if let Err(error) = tokio::fs::rename(part_path, final_path).await {
        let _ = tokio::fs::remove_file(part_path).await;
        return Err(format!("Failed to finalize downloaded update: {error}"));
    }
    Ok(())
}

async fn https_get_bytes(
    url_str: &str,
    current_version: &str,
    accept: Option<&str>,
    timeout: Duration,
) -> Result<(StatusCode, Bytes), String> {
    let resp = https_get_stream(url_str, current_version, accept, timeout).await?;
    let status = resp.status();
    let collected = tokio::time::timeout(timeout, async {
        let mut body = resp.into_body();
        let mut bytes = Vec::new();
        while let Some(frame) = body.frame().await {
            let frame = frame.map_err(|e| format!("Failed to read HTTP response: {e}"))?;
            if let Some(chunk) = frame.data_ref() {
                if chunk.len() > MAX_METADATA_BYTES.saturating_sub(bytes.len()) { return Err("Release metadata is too large".to_string()); }
                bytes.extend_from_slice(chunk);
            }
        }
        Ok(Bytes::from(bytes))
    })
        .await
        .map_err(|_| "Request body timed out".to_string())?
        ?;
    Ok((status, collected))
}

async fn https_get_stream(
    initial_url: &str,
    current_version: &str,
    accept: Option<&str>,
    timeout: Duration,
) -> Result<http::Response<Incoming>, String> {
    let mut current_url =
        Url::parse(initial_url).map_err(|e| format!("Invalid URL '{initial_url}': {e}"))?;

    for _ in 0..=MAX_REDIRECTS {
        if !trusted_update_host(&current_url) { return Err("Untrusted update URL".into()); }
        let resp = send_single_get(&current_url, current_version, accept, timeout).await?;
        let status = resp.status();
        if matches!(
            status,
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        ) {
            let loc = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "Redirect missing Location header".to_string())?;
            current_url = current_url
                .join(loc)
                .map_err(|e| format!("Invalid redirect URL '{loc}': {e}"))?;
            continue;
        }
        return Ok(resp);
    }

    Err("Too many HTTP redirects".to_string())
}

async fn send_single_get(
    url: &Url,
    current_version: &str,
    accept: Option<&str>,
    timeout: Duration,
) -> Result<http::Response<Incoming>, String> {
    if url.scheme() != "https" {
        return Err("Only HTTPS update URLs are allowed".to_string());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "URL missing host".to_string())?
        .to_string();
    let port = url.port_or_known_default().unwrap_or(443);

    let mut path_and_query = url.path().to_string();
    if path_and_query.is_empty() {
        path_and_query.push('/');
    }
    if let Some(q) = url.query() {
        path_and_query.push('?');
        path_and_query.push_str(q);
    }

    let tcp = tokio::time::timeout(timeout, TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| format!("Connection to {host} timed out"))?
        .map_err(|e| format!("Failed to connect to {host}: {e}"))?;

    let native_connector = native_tls::TlsConnector::new()
        .map_err(|e| format!("TLS initialization failed: {e}"))?;
    let tls_connector = tokio_native_tls::TlsConnector::from(native_connector);
    let tls_stream = tokio::time::timeout(timeout, tls_connector.connect(&host, tcp))
        .await
        .map_err(|_| format!("TLS handshake with {host} timed out"))?
        .map_err(|e| format!("TLS handshake failed: {e}"))?;

    let io = TokioIo::new(tls_stream);
    let (mut sender, conn) = tokio::time::timeout(timeout, http1::handshake(io))
        .await
        .map_err(|_| "HTTP handshake timed out".to_string())?
        .map_err(|e| format!("HTTP handshake failed: {e}"))?;

    tokio::spawn(async move {
        if let Err(err) = conn.await {
            tracing::debug!("updater HTTP connection closed: {err}");
        }
    });

    let host_header = if port == 443 {
        host.clone()
    } else {
        format!("{host}:{port}")
    };

    let mut builder = Request::builder()
        .method(Method::GET)
        .uri(&path_and_query)
        .header(header::HOST, host_header)
        .header(header::USER_AGENT, format!("DearPing/{current_version}"))
        .header(header::CONNECTION, "close");

    if let Some(acc) = accept {
        builder = builder.header(header::ACCEPT, acc);
    }

    let req = builder
        .body(Empty::<Bytes>::new())
        .map_err(|e| format!("Failed to construct HTTP request: {e}"))?;

    tokio::time::timeout(timeout, sender.send_request(req))
        .await
        .map_err(|_| "HTTP request timed out".to_string())?
        .map_err(|e| format!("HTTP request failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failed_download_replacement_preserves_the_previous_verified_file() {
        let dir = std::env::temp_dir().join(format!("dearping-finalize-update-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let final_path = dir.join("DearPing-setup.exe");
        let part_path = dir.join("new.part");
        tokio::fs::write(&final_path, b"previous verified download").await.unwrap();
        // A missing partial file (for example, external temporary-file cleanup)
        // must not destroy the already verified installer.
        assert!(finalize_download(&part_path, &final_path).await.is_err());
        assert_eq!(tokio::fs::read(&final_path).await.unwrap(), b"previous verified download");
        tokio::fs::write(&part_path, b"new verified download").await.unwrap();
        finalize_download(&part_path, &final_path).await.unwrap();
        assert_eq!(tokio::fs::read(&final_path).await.unwrap(), b"new verified download");
        assert!(!part_path.exists());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[test]
    fn semver_comparison_handles_v_prefix_and_two_part_tags() {
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.2.0", "v0.2.0-beta.1"));
        assert!(!is_newer_version("1.1.0", "v1.1.0+build.2"));
    }

    fn release_asset(tag: &str, name: &str) -> GitHubReleaseAsset {
        GitHubReleaseAsset {
            name: name.into(),
            browser_download_url: format!("https://github.com/NCFXZ/DearPing/releases/download/{tag}/{name}"),
            size: 100,
            digest: Some(format!("sha256:{}", "ab".repeat(32))),
        }
    }

    fn release(tag: &str, name: &str) -> GitHubRelease {
        GitHubRelease { tag_name: tag.into(), html_url: GITHUB_RELEASES_PAGE.into(), body: None,
            draft: false, prerelease: false, assets: vec![release_asset(tag, name)] }
    }

    #[test]
    fn release_check_requires_the_exact_tag_and_ranks_only_matching_installers() {
        let mut release = release("v1.1.0", "DearPing.msi");
        release.assets[0].digest = None;
        release.assets.insert(0, release_asset("v1.0.0", "old-setup.exe"));
        let result = select_platform_release(vec![release.clone()], "1.0.0", "windows");
        assert!(result.has_update);
        assert_eq!(result.asset_name.as_deref(), Some("DearPing.msi"));

        release.assets.pop();
        let result = select_platform_release(vec![release], "1.0.0", "windows");
        assert!(!result.has_update);
        assert_eq!(result.latest_version, "1.0.0");
        assert!(result.asset_download_url.is_none());
        assert_eq!(result.release_url, GITHUB_RELEASES_PAGE);
    }

    #[test]
    fn mac_releases_use_semantic_precedence_and_platform_assets_independently_of_latest() {
        let mut draft = release("v4.0.0", "preview.dmg");
        draft.draft = true;
        let mut prerelease = release("v3.0.0", "preview.dmg");
        prerelease.prerelease = true;
        let history = vec![draft, prerelease, release("v2.0.0-rc.1", "preview.dmg"),
            release("v1.12.0", "windows-setup.exe"), release("v1.2.0", "older.dmg"),
            release("v1.10.1", "current.dmg"), release("v1.0.0", "old.dmg")];
        let mac = select_platform_release(history.clone(), "1.1.0", "macos");
        assert!(mac.has_update);
        assert_eq!(mac.latest_version, "1.10.1");
        assert_eq!(mac.asset_name.as_deref(), Some("current.dmg"));
        assert_eq!(mac.release_url, "https://github.com/NCFXZ/DearPing/releases/tag/v1.10.1");
        assert!(!select_platform_release(history, "1.10.1+local", "macos").has_update);
        assert!(!select_platform_release(vec![release("v1.1.0", "Mac.dmg")], "1.0.0", "windows").has_update);
        assert!(!select_platform_release(vec![], "1.1.0", "macos").has_update);
    }

    #[test]
    fn windows_update_is_found_when_the_latest_release_is_mac_only() {
        let releases = vec![release("v1.3.0", "Mac.dmg"), release("v1.2.0", "DearPing-setup.exe")];
        let result = select_platform_release(releases, "1.1.0", "windows");
        assert_eq!(result.latest_version, "1.2.0");
        assert_eq!(result.asset_name.as_deref(), Some("DearPing-setup.exe"));
    }

    #[test]
    fn windows_selects_a_complete_setup_when_a_higher_ranked_candidate_cannot_be_verified() {
        let tag = "v1.3.0";
        let mut newest = release(tag, "Unfinished-setup.exe");
        newest.assets[0].size = 0;
        let mut missing_digest = release_asset(tag, "MissingDigest-setup.exe");
        missing_digest.digest = None;
        let mut malformed_digest = release_asset(tag, "MalformedDigest-setup.exe");
        malformed_digest.digest = Some("sha256:incomplete".into());
        let mut oversized = release_asset(tag, "Oversized-setup.exe");
        oversized.size = MAX_ASSET_BYTES + 1;
        newest.assets.extend([missing_digest, malformed_digest, oversized]);
        let older = release("v1.2.0", "DearPing_1.2.0-setup.exe");
        let result = select_platform_release(vec![newest.clone(), older], "1.1.1", "windows");
        assert_eq!(result.latest_version, "1.2.0");
        newest.assets.push(release_asset(tag, "DearPing_1.3.0-setup.exe"));
        let result = select_platform_release(vec![newest], "1.1.1", "windows");
        assert_eq!(result.asset_name.as_deref(), Some("DearPing_1.3.0-setup.exe"));
    }

    #[test]
    fn shared_release_keeps_mac_feed_and_deltas_out_of_windows_updates() {
        let tag = "v1.2.0";
        let mut release = release(tag, "DearPing_1.2.0_aarch64.dmg");
        release.assets.push(release_asset(tag, "appcast.xml"));
        release.assets.push(release_asset(tag, "DearPing_1.2.0_from_1.1.0_aarch64.delta"));
        release.assets.push(release_asset(tag, "DearPing_1.2.0_darwin.zip"));
        assert!(!select_platform_release(vec![release.clone()], "1.1.1", "windows").has_update);

        release.assets.push(release_asset(tag, "DearPing_1.2.0_x64-setup.exe"));
        let mac = select_platform_release(vec![release.clone()], "1.1.0", "macos");
        assert_eq!(mac.asset_name.as_deref(), Some("DearPing_1.2.0_aarch64.dmg"));
        let windows = select_platform_release(vec![release], "1.1.1", "windows");
        assert_eq!(windows.asset_name.as_deref(), Some("DearPing_1.2.0_x64-setup.exe"));
    }

    #[test]
    #[cfg(any(not(windows), target_arch = "x86_64"))]
    fn windows_update_ignores_installers_for_other_architectures() {
        let tag = "v1.2.1";
        let mut candidate = release(tag, "DearPing_1.2.1_arm64-setup.exe");
        candidate.assets.push(release_asset(tag, "DearPing_1.2.1_x86-setup.exe"));
        assert!(!select_platform_release(vec![candidate.clone()], "1.1.1", "windows").has_update);
        candidate.assets.push(release_asset(tag, "DearPing-setup.exe"));
        candidate.assets.push(release_asset(tag, "DearPing_1.2.1_x86_64-setup.exe"));
        let selected = select_platform_release(vec![candidate], "1.1.1", "windows");
        assert_eq!(selected.asset_name.as_deref(), Some("DearPing_1.2.1_x86_64-setup.exe"));
    }

    #[test]
    fn a_staged_update_from_an_earlier_run_must_match_the_current_release() {
        let dir = std::env::temp_dir().join(format!("dearping-cached-update-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let name = "DearPing-setup.exe";
        let bytes = b"downloaded before restart";
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let mut candidate = release("v1.2.1", name);
        candidate.assets[0].size = bytes.len() as u64;
        candidate.assets[0].digest = Some(format!("sha256:{}", hex::encode(Sha256::digest(bytes))));
        let selected = select_platform_release(vec![candidate], "1.1.1", "windows");
        assert_eq!(selected.cached_update(&dir).unwrap().path(), path);
        std::fs::write(&path, vec![0; bytes.len()]).unwrap();
        assert!(selected.cached_update(&dir).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn an_open_verified_setup_rejects_changes_until_the_launcher_releases_it() {
        let dir = std::env::temp_dir().join(format!("dearping-update-handle-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("DearPing-setup.exe");
        let renamed = dir.join("renamed-setup.exe");
        let bytes = b"verified installer fixture";
        std::fs::write(&path, bytes).unwrap();
        let update = VerifiedUpdate { path: path.clone(), size: bytes.len() as u64, digest: hex::encode(Sha256::digest(bytes)) };

        let (handle, canonical) = update.open_for_install(&dir).unwrap();
        assert_eq!(std::fs::read(&canonical).unwrap(), bytes);
        assert!(std::fs::write(&path, b"changed fixture").is_err());
        assert!(std::fs::rename(&path, &renamed).is_err());
        drop(handle);
        std::fs::rename(&path, &renamed).unwrap();
        assert_eq!(std::fs::read(&renamed).unwrap(), bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn installation_rechecks_a_complete_file_even_when_its_size_did_not_change() {
        let dir = std::env::temp_dir().join(format!("dearping-install-verification-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("DearPing-setup.exe");
        let bytes = b"downloaded fixture";
        std::fs::write(&path, bytes).unwrap();
        let update = VerifiedUpdate { path: path.clone(), size: bytes.len() as u64, digest: hex::encode(Sha256::digest(bytes)) };
        assert!(update.open_for_install(&dir).is_ok());
        std::fs::write(path, vec![0; bytes.len()]).unwrap();
        assert!(update.open_for_install(&dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn asset_selector_prefers_platform_installer() {
        let assets = vec![
            GitHubReleaseAsset {
                name: "DearPing_0.2.0_x64-setup.exe".into(),
                browser_download_url: "https://example.com/setup.exe".into(),
                size: 12_000_000,
                digest: None,
            },
            GitHubReleaseAsset {
                name: "DearPing.exe".into(),
                browser_download_url: "https://example.com/portable.exe".into(),
                size: 10_000_000,
                digest: None,
            },
            GitHubReleaseAsset {
                name: "DearPing_0.2.0_aarch64.dmg".into(),
                browser_download_url: "https://example.com/app.dmg".into(),
                size: 11_000_000,
                digest: None,
            },
            GitHubReleaseAsset {
                name: "DearPing_0.2.0_x64-setup.exe.sig".into(),
                browser_download_url: "https://example.com/setup.sig".into(),
                size: 256,
                digest: None,
            },
        ];

        assert_eq!(
            select_platform_asset(&assets, "windows").map(|a| a.name.as_str()),
            Some("DearPing_0.2.0_x64-setup.exe")
        );
        assert_eq!(
            select_platform_asset(&assets, "macos").map(|a| a.name.as_str()),
            Some("DearPing_0.2.0_aarch64.dmg")
        );
    }

    #[test]
    fn update_urls_reject_foreign_repos_credentials_insecure_and_lookalike_hosts() {
        let valid = "https://github.com/NCFXZ/DearPing/releases/download/v0.2.0/DearPing-setup.exe";
        assert_eq!(release_asset_tag(valid, "DearPing-setup.exe").unwrap(), "v0.2.0");
        for url in [valid.replace("https:", "http:"), valid.replace("github.com/", "github.com.evil/"), valid.replace("NCFXZ/", "attacker/"), valid.replace("github.com/", "user@github.com/"), valid.replace("github.com/", "github.com:8443/"), format!("{valid}?redirect=evil")] {
            assert!(release_asset_tag(&url, "DearPing-setup.exe").is_err(), "{url}");
        }
        assert!(is_trusted_release_page(GITHUB_RELEASES_PAGE));
        assert!(!is_trusted_release_page("https://github.com/NCFXZ/DearPing/releases-evil"));
        assert!(!is_trusted_release_page("https://github.com.evil/NCFXZ/DearPing/releases"));
    }

    #[test]
    fn asset_names_and_digests_reject_shell_paths_and_malformed_integrity() {
        assert!(valid_asset_name("DearPing_0.2.0_x64-setup.exe"));
        for name in ["", ".", "..", "../setup.exe", "C:\\evil.exe", "x%PATH%.exe", "x&echo.exe", "x\n.exe", "NUL.exe", "setup.exe.", ".hidden.exe"] { assert!(!valid_asset_name(name), "{name}"); }
        assert_eq!(parse_sha256(&format!("sha256:{}", "AB".repeat(32))), Some("ab".repeat(32)));
        for digest in ["sha256:bad", "sha512:abcd", "", "sha256:zzzz"] { assert!(parse_sha256(digest).is_none()); }
    }

    #[test]
    fn complete_corrupt_truncated_and_oversized_downloads_have_distinct_outcomes() {
        let original = b"verified installer bytes";
        let hash = Sha256::digest(original);
        let expected = hex::encode(hash);
        assert!(verify_download_integrity(original.len() as u64, original.len() as u64, &hash, &expected).is_ok());
        assert!(verify_download_integrity(original.len() as u64 - 1, original.len() as u64, &hash, &expected).is_err());
        assert!(verify_download_integrity(original.len() as u64 + 1, original.len() as u64, &hash, &expected).is_err());
        assert!(verify_download_integrity(original.len() as u64, original.len() as u64, &Sha256::digest(b"corrupt installer bytes"), &expected).is_err());
    }
}
