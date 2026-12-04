use base64::{engine::general_purpose::STANDARD as BASE64, Engine};

const ANIMATED_AVATAR_PREFIX: &str = "data:image/gif;base64,";
const MAX_AVATAR_DATA_BYTES: usize = 512 * 1024;
const MAX_IMAGE_PIXELS: u32 = 40_000_000;

/// Matches the embedded raster formats accepted by the UI. Network URLs and SVG
/// are never persisted as custom avatars; the bound includes the base64 encoding.
pub(crate) fn valid_custom_avatar(value: &Option<String>) -> bool {
    let Some(value) = value.as_deref().filter(|v| !v.is_empty()) else { return true; };
    valid_avatar_data(value)
}

fn valid_avatar_data(value: &str) -> bool {
    if is_animated_avatar(value) {
        return valid_animated_avatar(value);
    }
    value.len() <= MAX_AVATAR_DATA_BYTES
        && ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,"]
            .iter().any(|prefix| value.strip_prefix(prefix).is_some_and(|data| !data.is_empty() && BASE64.decode(data).is_ok()))
}

pub(crate) fn is_animated_avatar(value: &str) -> bool {
    value.starts_with(ANIMATED_AVATAR_PREFIX)
}

pub(crate) fn valid_animated_avatar(value: &str) -> bool {
    if value.len() > MAX_AVATAR_DATA_BYTES {
        return false;
    }
    let Some(data) = value.strip_prefix(ANIMATED_AVATAR_PREFIX) else { return false; };
    let Ok(bytes) = BASE64.decode(data) else { return false; };
    if bytes.len() < 10 || !matches!(&bytes[..6], b"GIF87a" | b"GIF89a") {
        return false;
    }
    let width = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    let height = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    (1..=MAX_IMAGE_PIXELS).contains(&(width * height))
}

/// Peers before GIF support drop a whole message whose avatar fails their png/jpeg/webp
/// check, so an animated avatar travels in its own field and they show the preset avatar.
/// Returns `(legacy, animated)` wire fields.
pub(crate) fn split_animated_avatar(avatar: &Option<String>) -> (Option<String>, Option<String>) {
    match avatar.as_deref() {
        Some(value) if is_animated_avatar(value) => (None, avatar.clone()),
        _ => (avatar.clone(), None),
    }
}

/// Inverse of [`split_animated_avatar`]: a valid animated avatar wins over the legacy one.
pub(crate) fn join_animated_avatar(legacy: Option<String>, animated: Option<String>) -> Option<String> {
    animated.filter(|v| valid_animated_avatar(v)).or(legacy)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE_GIF: &str = "data:image/gif;base64,R0lGODdhAQABAIAAAAAAAP///ywAAAAAAQABAAACAkQBADs=";
    #[test]
    fn custom_avatars_only_accept_bounded_embedded_raster_data() {
        for value in [None, Some(String::new()), Some("data:image/png;base64,YQ==".into()), Some("data:image/webp;base64,YQ==".into()), Some(SAMPLE_GIF.into())] {
            assert!(valid_custom_avatar(&value));
        }
        for value in ["https://example.com/avatar.png".into(), "data:image/svg+xml;base64,YQ==".into(), "data:image/png;base64,!".into(), format!("data:image/png;base64,{}", "A".repeat(512 * 1024))] {
            assert!(!valid_custom_avatar(&Some(value)));
        }
    }

    #[test]
    fn animated_avatars_travel_beside_the_legacy_field() {
        let gif = Some(SAMPLE_GIF.to_string());
        let png = Some("data:image/png;base64,YQ==".to_string());
        assert_eq!(split_animated_avatar(&gif), (None, gif.clone()));
        assert_eq!(split_animated_avatar(&png), (png.clone(), None));
        assert_eq!(split_animated_avatar(&None), (None, None));
        assert_eq!(join_animated_avatar(None, gif.clone()), gif);
        assert_eq!(join_animated_avatar(png.clone(), None), png);
        // Only a valid GIF may replace the legacy value.
        assert_eq!(join_animated_avatar(png.clone(), png.clone()), png);
        assert_eq!(join_animated_avatar(png.clone(), Some("data:image/gif;base64,!".into())), png);
    }

    #[test]
    fn gif_must_have_matching_raster_header_and_bounded_dimensions() {
        for invalid in [
            b"PNG89a\x01\x00\x01\x00".as_slice(),
            b"GIF89a\x00\x00\x01\x00",
            b"GIF89a\xff\xff\xff\xff",
            b"GIF89a\x01\x00",
        ] {
            let value = format!("{ANIMATED_AVATAR_PREFIX}{}", BASE64.encode(invalid));
            assert!(!valid_custom_avatar(&Some(value)));
        }
        assert!(valid_animated_avatar(SAMPLE_GIF));
    }
}
