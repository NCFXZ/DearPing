use base64::{engine::general_purpose::STANDARD as BASE64, Engine};

/// Matches the embedded raster formats accepted by the UI. Network URLs and SVG
/// are never persisted as custom avatars; the bound includes the base64 encoding.
pub(crate) fn valid_custom_avatar(value: &Option<String>) -> bool {
    let Some(value) = value.as_deref().filter(|v| !v.is_empty()) else { return true; };
    if value.len() > 512 * 1024 { return false; }
    ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,"]
        .iter().any(|prefix| value.strip_prefix(prefix).map_or(false, |data| !data.is_empty() && BASE64.decode(data).is_ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_avatars_only_accept_bounded_embedded_raster_data() {
        for value in [None, Some(String::new()), Some("data:image/png;base64,YQ==".into()), Some("data:image/webp;base64,YQ==".into())] {
            assert!(valid_custom_avatar(&value));
        }
        for value in ["https://example.com/avatar.png".into(), "data:image/svg+xml;base64,YQ==".into(), "data:image/png;base64,!".into(), format!("data:image/png;base64,{}", "A".repeat(512 * 1024))] {
            assert!(!valid_custom_avatar(&Some(value)));
        }
    }
}
