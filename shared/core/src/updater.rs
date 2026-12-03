use bytes::Bytes;
use http::{header, Method, Request, StatusCode};
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use url::Url;

pub const GITHUB_REPO_OWNER: &str = "NCFXZ";
pub const GITHUB_REPO_NAME: &str = "DearPing";
pub const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/NCFXZ/DearPing/releases/latest";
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
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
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
                if lower.ends_with(".exe")
                    && (lower.contains("setup") || lower.contains("installer"))
                {
                    100
                } else if lower.ends_with(".msi") {
                    90
                } else if lower.ends_with(".exe")
                    && (lower.contains("dearping") || lower.contains("win"))
                {
                    80
                } else if lower.ends_with(".exe") {
                    70
                } else if lower.ends_with(".zip") && lower.contains("win") {
                    50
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
        GITHUB_RELEASES_API,
        current_version,
        Some("application/vnd.github+json"),
        Duration::from_secs(15),
    )
    .await?;

    // If the repository has no published releases yet, GitHub returns 404 — treat cleanly as up-to-date.
    if status == StatusCode::NOT_FOUND {
        return Ok(ReleaseCheckResult {
            latest_version: current_version.to_string(),
            has_update: false,
            release_notes: None,
            release_url: GITHUB_RELEASES_PAGE.to_string(),
            asset_name: None,
            asset_download_url: None,
            asset_size: None,
        });
    }

    if !status.is_success() {
        return Err(format!("GitHub Releases API returned HTTP {}", status.as_u16()));
    }

    let release: GitHubRelease = serde_json::from_slice(&body)
        .map_err(|e| format!("Failed to parse GitHub release metadata: {e}"))?;

    let latest_clean = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let has_update = !release.draft && !release.prerelease && is_newer_version(current_version, &latest_clean);
    let chosen = select_platform_asset(&release.assets, platform).filter(|a| valid_asset_name(&a.name) && release_asset_tag(&a.browser_download_url, &a.name).is_ok());
    let release_url = if !is_trusted_release_page(&release.html_url) {
        GITHUB_RELEASES_PAGE.to_string()
    } else {
        release.html_url
    };

    Ok(ReleaseCheckResult {
        latest_version: latest_clean,
        has_update,
        release_notes: release.body.filter(|b| !b.trim().is_empty()),
        release_url,
        asset_name: chosen.map(|a| a.name.clone()),
        asset_download_url: chosen.map(|a| a.browser_download_url.clone()),
        asset_size: chosen.and_then(|a| (a.size > 0).then_some(a.size)),
    })
}

pub async fn download_release_asset<F>(
    download_url: &str,
    dest_dir: &Path,
    asset_name: &str,
    current_version: &str,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, Option<u64>),
{
    if !valid_asset_name(asset_name) { return Err("Invalid release asset filename".into()); }
    let safe_name = asset_name;
    let tag = release_asset_tag(download_url, asset_name)?;
    // A download is installable only when GitHub metadata binds this exact repository,
    // tag, filename, size and SHA-256. Redirect locations are checked independently.
    let metadata_url = format!("https://api.github.com/repos/{GITHUB_REPO_OWNER}/{GITHUB_REPO_NAME}/releases/tags/{tag}");
    let (metadata_status, metadata) = https_get_bytes(&metadata_url, current_version, Some("application/vnd.github+json"), Duration::from_secs(20)).await?;
    if !metadata_status.is_success() { return Err("Could not verify update metadata".into()); }
    let release: GitHubRelease = serde_json::from_slice(&metadata).map_err(|_| "Invalid update metadata")?;
    if release.draft || release.prerelease { return Err("Unpublished or prerelease updates are not installable".into()); }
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

    if final_path.exists() {
        let _ = tokio::fs::remove_file(&final_path).await;
    }
    tokio::fs::rename(&part_path, &final_path)
        .await
        .map_err(|e| format!("Failed to finalize downloaded update: {e}"))?;

    on_progress(downloaded, total_bytes.or(Some(downloaded)));
    Ok(final_path)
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

    #[test]
    fn semver_comparison_handles_v_prefix_and_two_part_tags() {
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.2.0", "v0.2.0-beta.1"));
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
