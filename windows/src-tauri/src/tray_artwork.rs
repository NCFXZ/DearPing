//! Tray icon drawn like the macOS menu-bar double heart.
//!
//! The masks are the Mac template images (alpha only). The hearts use one ink color that follows
//! the taskbar theme; while do-not-disturb is on, the front heart takes the `--dnd` design token
//! color, exactly as the Mac status item tints its front heart.

use dearping_core::platform::TrayArtwork;
use std::sync::Arc;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY,
    KEY_QUERY_VALUE, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::SM_CXSMICON;

const FULL_HEARTS: &[u8] = include_bytes!("../icons/tray-template.png");
const BACK_HEART: &[u8] = include_bytes!("../icons/tray-back-template.png");
const FRONT_HEART: &[u8] = include_bytes!("../icons/tray-front-template.png");
const UI_STYLES: &str = include_str!("../../../shared/ui/src/styles.css");
const PERSONALIZE_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const BLACK: u32 = 0x000000;
const WHITE: u32 = 0xffffff;

pub fn artwork(dnd_enabled: bool, light_taskbar: bool) -> Option<TrayArtwork> {
    let ink = if light_taskbar { BLACK } else { WHITE };
    if !dnd_enabled { return compose(&[(FULL_HEARTS, ink)], icon_size()); }
    let front = dnd_color(light_taskbar).unwrap_or(ink);
    compose(&[(BACK_HEART, ink), (FRONT_HEART, front)], icon_size())
}

/// Windows 10 1903+ stores the taskbar ("system") theme separately from the app theme. Older
/// builds have no value and always use a dark taskbar.
pub fn taskbar_is_light() -> bool {
    let subkey = wide(PERSONALIZE_SUBKEY);
    let value = wide("SystemUsesLightTheme");
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, subkey.as_ptr(), value.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(),
            (&mut data as *mut u32).cast(), &mut size)
    };
    status == ERROR_SUCCESS && data == 1
}

/// Calls `changed` whenever the taskbar switches between light and dark.
pub fn watch_taskbar_theme(changed: Arc<dyn Fn() + Send + Sync>) {
    let _ = std::thread::Builder::new().name("dearping-taskbar-theme".into()).spawn(move || unsafe {
        let subkey = wide(PERSONALIZE_SUBKEY);
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_NOTIFY | KEY_QUERY_VALUE, &mut key) != ERROR_SUCCESS {
            return;
        }
        let mut light = taskbar_is_light();
        // Blocks until a value under the key is written; the registration is renewed each time.
        while RegNotifyChangeKeyValue(key, 0, REG_NOTIFY_CHANGE_LAST_SET, std::ptr::null_mut(), 0) == ERROR_SUCCESS {
            let now = taskbar_is_light();
            if now != light {
                light = now;
                changed();
            }
        }
        RegCloseKey(key);
    });
}

/// The notification-area icon size at the system DPI. The cropped masks are never enlarged
/// here; above that the shell scales them.
fn icon_size() -> u32 {
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
    let crop = mask_alpha(FULL_HEARTS).map_or(36, |(alpha, width, height)| content_square(&alpha, width, height).2);
    u32::try_from(size).ok().filter(|&size| size > 0).unwrap_or(16).min(crop as u32)
}

fn mask_alpha(png: &[u8]) -> Option<(Vec<f32>, usize, usize)> {
    let mask = tauri::image::Image::from_bytes(png).ok()?;
    let (width, height) = (mask.width() as usize, mask.height() as usize);
    let alpha: Vec<f32> = mask.rgba().iter().skip(3).step_by(4).map(|&a| f32::from(a) / 255.0).collect();
    (alpha.len() == width * height).then_some((alpha, width, height))
}

/// Square `(x, y, side)` around the hearts with a one-pixel margin. The Mac masks keep menu-bar
/// padding, which would leave the hearts visibly smaller than other notification-area icons.
fn content_square(alpha: &[f32], width: usize, height: usize) -> (usize, usize, usize) {
    let covered = |x: usize, y: usize| alpha[y * width + x] > 0.0;
    let columns: Vec<usize> = (0..width).filter(|&x| (0..height).any(|y| covered(x, y))).collect();
    let rows: Vec<usize> = (0..height).filter(|&y| (0..width).any(|x| covered(x, y))).collect();
    let (Some(&left), Some(&right), Some(&top), Some(&bottom)) = (columns.first(), columns.last(), rows.first(), rows.last())
    else { return (0, 0, width.min(height)); };
    let side = ((right - left + 1).max(bottom - top + 1) + 2).min(width.min(height));
    let start = |low: usize, high: usize, limit: usize| (low + high).div_ceil(2).saturating_sub(side / 2).min(limit - side);
    (start(left, right, width), start(top, bottom, height), side)
}

/// Light (`:root`) or dark (`:root[data-theme="dark"]`) value of the shared `--dnd` token.
fn dnd_color(light: bool) -> Option<u32> {
    let scope = if light { ":root {" } else { ":root[data-theme=\"dark\"] {" };
    css_hex_token(UI_STYLES, scope, "--dnd:")
}

fn css_hex_token(css: &str, scope: &str, token: &str) -> Option<u32> {
    let start = css.find(scope)? + scope.len();
    let block = &css[start..start + css[start..].find('}')?];
    let value = block[block.find(token)? + token.len()..].trim_start();
    let hex = value.strip_prefix('#')?.get(..6)?;
    u32::from_str_radix(hex, 16).ok()
}

/// Draws each alpha mask in its color, later layers over earlier ones. All layers share the crop
/// around the full double heart, so the front heart stays registered over the rear one.
fn compose(layers: &[(&[u8], u32)], size: u32) -> Option<TrayArtwork> {
    let n = size as usize;
    let (full, full_width, full_height) = mask_alpha(FULL_HEARTS)?;
    let (left, top, side) = content_square(&full, full_width, full_height);
    // Straight RGB in 0..=1 plus coverage.
    let mut pixels = vec![[0.0f32; 4]; n * n];
    for &(png, rgb) in layers {
        let (alpha, width, height) = mask_alpha(png)?;
        if (width, height) != (full_width, full_height) { return None; }
        let cropped: Vec<f32> = (top..top + side).flat_map(|y| alpha[y * width + left..y * width + left + side].to_vec()).collect();
        let color = [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff].map(|channel| channel as f32 / 255.0);
        for (pixel, coverage) in pixels.iter_mut().zip(resample(&cropped, side, side, n)) {
            if coverage <= 0.0 { continue; }
            let below = pixel[3] * (1.0 - coverage);
            let total = coverage + below;
            for channel in 0..3 { pixel[channel] = (color[channel] * coverage + pixel[channel] * below) / total; }
            pixel[3] = total;
        }
    }
    let rgba = pixels.iter().flatten().map(|&value| (value.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    Some(TrayArtwork { rgba, width: size, height: size })
}

/// Area-averaged downscale of a `width × height` coverage mask to `n × n`.
fn resample(source: &[f32], width: usize, height: usize, n: usize) -> Vec<f32> {
    let (step_x, step_y) = (width as f32 / n as f32, height as f32 / n as f32);
    let mut out = vec![0.0; n * n];
    for y in 0..n {
        let (top, bottom) = (y as f32 * step_y, (y + 1) as f32 * step_y);
        for x in 0..n {
            let (left, right) = (x as f32 * step_x, (x + 1) as f32 * step_x);
            let mut sum = 0.0;
            for row in top.floor() as usize..(bottom.ceil() as usize).min(height) {
                let cover_y = bottom.min(row as f32 + 1.0) - top.max(row as f32);
                for column in left.floor() as usize..(right.ceil() as usize).min(width) {
                    let cover_x = right.min(column as f32 + 1.0) - left.max(column as f32);
                    sum += source[row * width + column] * cover_x.max(0.0) * cover_y.max(0.0);
                }
            }
            out[y * n + x] = sum / (step_x * step_y);
        }
    }
    out
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(artwork: &TrayArtwork, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * artwork.width + x) * 4) as usize;
        artwork.rgba[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn dnd_color_comes_from_the_shared_design_tokens() {
        let light = dnd_color(true).expect("light --dnd token");
        let dark = dnd_color(false).expect("dark --dnd token");
        assert_ne!(light, dark);
        assert_eq!(css_hex_token(":root { --a: 1px; --dnd: #12aBef; }", ":root {", "--dnd:"), Some(0x12abef));
        assert_eq!(css_hex_token(":root { --a: 1px; } x { --dnd: #12abef; }", ":root {", "--dnd:"), None, "outside scope");
    }

    fn crop() -> (u32, u32, u32) {
        let (alpha, width, height) = mask_alpha(FULL_HEARTS).unwrap();
        let (x, y, side) = content_square(&alpha, width, height);
        (x as u32, y as u32, side as u32)
    }

    #[test]
    fn hearts_follow_the_taskbar_ink_and_tint_only_the_front_heart_for_dnd() {
        let (left, top, side) = crop();
        let compose_at = |dnd: bool, light: bool| {
            let ink = if light { BLACK } else { WHITE };
            let layers: Vec<(&[u8], u32)> = if dnd {
                vec![(BACK_HEART, ink), (FRONT_HEART, dnd_color(light).unwrap())]
            } else {
                vec![(FULL_HEARTS, ink)]
            };
            compose(&layers, side).unwrap()
        };
        // In the 36px masks (24, 22) is inside the front heart and (8, 10) inside the rear one.
        let (front, rear) = ((24 - left, 22 - top), (8 - left, 10 - top));
        let off = compose_at(false, true);
        assert_eq!(off.rgba.len(), (side * side * 4) as usize);
        assert_eq!(pixel(&off, front.0, front.1), [0, 0, 0, 255]);
        assert_eq!(pixel(&off, rear.0, rear.1), [0, 0, 0, 255]);
        assert_eq!(pixel(&off, 0, 0)[3], 0, "transparent margin");

        let dnd = dnd_color(true).unwrap();
        let on = compose_at(true, true);
        assert_eq!(pixel(&on, front.0, front.1), [(dnd >> 16) as u8, (dnd >> 8) as u8, dnd as u8, 255]);
        assert_eq!(pixel(&on, rear.0, rear.1), [0, 0, 0, 255]);

        let dark = compose_at(true, false);
        assert_eq!(pixel(&dark, rear.0, rear.1), [255, 255, 255, 255]);
        let dnd_dark = dnd_color(false).unwrap();
        assert_eq!(pixel(&dark, front.0, front.1), [(dnd_dark >> 16) as u8, (dnd_dark >> 8) as u8, dnd_dark as u8, 255]);
    }

    #[test]
    fn hearts_fill_the_icon_like_other_notification_area_icons() {
        // The Mac masks: hearts span x 3..=32, y 5..=29 of 36px.
        assert_eq!(crop(), (2, 1, 32));
        let artwork = compose(&[(FULL_HEARTS, BLACK)], 32).unwrap();
        let covered: Vec<u32> = (0..32).filter(|&x| (0..32).any(|y| pixel(&artwork, x, y)[3] > 0)).collect();
        assert_eq!((covered.first(), covered.last()), (Some(&1), Some(&30)), "one-pixel side margins");
        assert_eq!(content_square(&[0.0; 4], 2, 2), (0, 0, 2), "empty mask keeps the whole frame");
    }

    #[test]
    fn downscaling_keeps_coverage() {
        let source = vec![1.0; 36 * 36];
        assert!(resample(&source, 36, 36, 16).iter().all(|&a| (a - 1.0).abs() < 1e-4));
        let mut half = vec![0.0; 36 * 36];
        for row in 0..36 { for column in 0..18 { half[row * 36 + column] = 1.0; } }
        let scaled = resample(&half, 36, 36, 24);
        let total: f32 = scaled.iter().sum();
        assert!((total - 24.0 * 12.0).abs() < 1e-2, "{total}");
        let artwork = artwork(true, true).expect("system-sized artwork");
        assert!(artwork.width >= 16 && artwork.width <= 36 && artwork.width == artwork.height);
    }
}
