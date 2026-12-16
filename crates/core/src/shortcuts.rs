//! Windows shortcuts (.lnk) that start FClient with arguments: a server's `--join <address>`, or `--join-last` (the
//! server you played last). Written through the Windows shell (IShellLink), the way Explorer makes them. A server's
//! shortcut gets the server's own logo when it has one, else FClient's icon.

use std::path::{Path, PathBuf};

/// Joins whatever server was played last, looked up when the shortcut is used.
pub const JOIN_LAST: &str = "--join-last";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Desktop,
    /// Start menu → Programs → FClient (right-click there to pin it to Start or the taskbar).
    StartMenu,
}

pub fn join_arguments(address: &str) -> String {
    format!("--join \"{address}\"")
}

/// A name Windows accepts as a file name: no reserved characters or names, no dots or spaces at the end, not too long.
pub fn file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut cleaned: String = cleaned.chars().take(80).collect();
    while cleaned.ends_with(['.', ' ']) {
        cleaned.pop();
    }
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    if cleaned.trim_matches('_').is_empty() || reserved.contains(&stem.as_str()) {
        return "FiveM server".to_string();
    }
    cleaned
}

/// An .ico from a server logo: a PNG is kept as it is (Windows reads PNG icons since Vista), a WebP (what Cfx.re
/// serves now) is decoded into a 32-bit bitmap icon. None for anything else, animations, or images over 256×256.
pub fn icon_from_image(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return ico_from_png(bytes);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return ico_from_webp(bytes);
    }
    None
}

fn ico_from_png(png: &[u8]) -> Option<Vec<u8>> {
    if png.len() < 24 || &png[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(png[20..24].try_into().ok()?);
    if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return None;
    }
    Some(ico(width, height, png))
}

fn ico_from_webp(webp: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(webp)).ok()?;
    let (width, height) = decoder.dimensions();
    if decoder.is_animated() || !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return None;
    }
    let mut pixels = vec![0; decoder.output_buffer_size()?];
    decoder.read_image(&mut pixels).ok()?;
    let channels = if decoder.has_alpha() { 4 } else { 3 };
    let (w, h) = (width as usize, height as usize);
    if pixels.len() != w * h * channels {
        return None;
    }
    // BITMAPINFOHEADER (its height counts the colour rows and the mask rows), then the rows bottom-up as BGRA, then
    // the 1-bit mask (all clear: the alpha channel says what's see-through).
    let mask_row = w.div_ceil(32) * 4;
    let mut dib = Vec::with_capacity(40 + w * h * 4 + mask_row * h);
    for value in [40u32, width, height * 2] {
        dib.extend_from_slice(&value.to_le_bytes());
    }
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&u32::try_from(w * h * 4 + mask_row * h).ok()?.to_le_bytes());
    dib.extend_from_slice(&[0; 16]); // resolution and palette: unused
    for row in pixels.chunks_exact(w * channels).rev() {
        for px in row.chunks_exact(channels) {
            dib.extend_from_slice(&[px[2], px[1], px[0], if channels == 4 { px[3] } else { 255 }]);
        }
    }
    dib.resize(dib.len() + mask_row * h, 0);
    Some(ico(width, height, &dib))
}

/// One image in an .ico: the 6-byte header, its 16-byte entry, then the image (PNG or bitmap).
fn ico(width: u32, height: u32, image: &[u8]) -> Vec<u8> {
    let mut ico = Vec::with_capacity(22 + image.len());
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // reserved, type 1 (icon), one image
    ico.push((width % 256) as u8); // 0 means 256
    ico.push((height % 256) as u8);
    ico.extend_from_slice(&[0, 0, 1, 0, 32, 0]); // no palette, reserved, 1 plane, 32 bits
    ico.extend_from_slice(&(image.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes()); // the image starts right after this header
    ico.extend_from_slice(image);
    ico
}

/// `<folder>\<name>.lnk`, or `<name> (2).lnk` and so on when a file with that name is there and isn't one of ours
/// (`ours` says whether an existing shortcut is the same one, which is replaced, so making it again doesn't pile up).
pub fn free_path(folder: &Path, name: &str, ours: impl Fn(&Path) -> bool) -> PathBuf {
    let base = file_name(name);
    for n in 1.. {
        let candidate = folder.join(if n == 1 { format!("{base}.lnk") } else { format!("{base} ({n}).lnk") });
        if !candidate.exists() || ours(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

#[cfg(windows)]
pub use windows_shell::{create, folder, is_same};

#[cfg(windows)]
mod windows_shell {
    use super::Place;
    use std::io;
    use std::path::{Path, PathBuf};
    use windows::core::{Interface, HSTRING, PWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ};
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};

    fn io_error(err: windows::core::Error) -> io::Error {
        io::Error::other(err.message())
    }

    /// COM for this thread while `f` runs (call from a thread of your own, such as spawn_blocking).
    fn with_com<T>(f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        // SAFETY: plain COM set-up on this thread, paired with CoUninitialize below when it worked.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let result = f();
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
        result
    }

    /// The desktop, or FClient's folder in the Start menu (made when needed).
    pub fn folder(place: Place) -> io::Result<PathBuf> {
        let id = match place {
            Place::Desktop => &FOLDERID_Desktop,
            Place::StartMenu => &FOLDERID_Programs,
        };
        // SAFETY: the returned string is copied and then freed with CoTaskMemFree, as the API asks.
        let path = unsafe {
            let raw: PWSTR = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(io_error)?;
            let path = PathBuf::from(raw.to_string().map_err(|e| io::Error::other(e.to_string()))?);
            CoTaskMemFree(Some(raw.0 as *const _));
            path
        };
        let path = if place == Place::StartMenu { path.join("FClient") } else { path };
        std::fs::create_dir_all(&path)?;
        Ok(path)
    }

    /// Whether the shortcut at `lnk` starts `exe` with `arguments` (one FClient made for the same thing).
    pub fn is_same(lnk: &Path, exe: &Path, arguments: &str) -> bool {
        with_com(|| {
            // SAFETY: COM calls on a link object made here; the buffer is ours and sized for the call.
            unsafe {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(io_error)?;
                link.cast::<IPersistFile>().map_err(io_error)?.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).map_err(io_error)?;
                let text = |buffer: &[u16]| String::from_utf16_lossy(&buffer[..buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len())]);
                let mut target = [0u16; 1024];
                link.GetPath(&mut target, std::ptr::null_mut(), 0).map_err(io_error)?;
                let mut args = [0u16; 1024];
                link.GetArguments(&mut args).map_err(io_error)?;
                Ok(same_file(Path::new(&text(&target)), exe) && text(&args) == arguments)
            }
        })
        .unwrap_or(false)
    }

    fn same_file(a: &Path, b: &Path) -> bool {
        match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
        }
    }

    /// Writes the shortcut at `lnk`: it starts `exe` with `arguments`, shows `icon` (or the exe's own icon).
    pub fn create(lnk: &Path, exe: &Path, arguments: &str, description: &str, icon: Option<&Path>) -> io::Result<()> {
        with_com(|| {
            // SAFETY: COM calls on a link object made here, with strings that live for each call.
            unsafe {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(io_error)?;
                link.SetPath(&HSTRING::from(exe.as_os_str())).map_err(io_error)?;
                link.SetArguments(&HSTRING::from(arguments)).map_err(io_error)?;
                if let Some(dir) = exe.parent() {
                    link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())).map_err(io_error)?;
                }
                link.SetDescription(&HSTRING::from(description)).map_err(io_error)?;
                link.SetIconLocation(&HSTRING::from(icon.unwrap_or(exe).as_os_str()), 0).map_err(io_error)?;
                link.cast::<IPersistFile>().map_err(io_error)?.Save(&HSTRING::from(lnk.as_os_str()), true).map_err(io_error)?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_names_become_file_names_windows_takes() {
        assert_eq!(file_name("Seed RP | Serious RP 18+"), "Seed RP _ Serious RP 18+");
        assert_eq!(file_name("  a:b*c?  "), "a_b_c_");
        assert_eq!(file_name("Ends with dots..."), "Ends with dots");
        assert_eq!(file_name("CON"), "FiveM server");
        assert_eq!(file_name("con.txt"), "FiveM server");
        assert_eq!(file_name("???"), "FiveM server");
        assert_eq!(file_name("line\nbreak"), "line_break");
        assert_eq!(file_name(&"x".repeat(200)).len(), 80);
        assert_eq!(join_arguments("cfx.re/join/abc123"), "--join \"cfx.re/join/abc123\"");
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&width.to_be_bytes());
        png.extend_from_slice(&height.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        png
    }

    #[test]
    fn only_small_pngs_become_icons() {
        let image = png(96, 96);
        let ico = icon_from_image(&image).unwrap();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 1, 0]);
        assert_eq!((ico[6], ico[7]), (96, 96));
        assert_eq!(u32::from_le_bytes(ico[14..18].try_into().unwrap()) as usize, image.len());
        assert_eq!(u32::from_le_bytes(ico[18..22].try_into().unwrap()), 22);
        assert_eq!(&ico[22..], &image[..]);
        assert_eq!((icon_from_image(&png(256, 256)).unwrap()[6], 0), (0, 0), "256 is written as 0");
        assert!(icon_from_image(&png(512, 512)).is_none());
        assert!(icon_from_image(&png(0, 10)).is_none());
        assert!(icon_from_image(b"GIF89a not a png at all......").is_none());
    }

    #[test]
    fn webp_logos_become_bitmap_icons() {
        // 2×2: red, green / blue, see-through white.
        let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0];
        let mut webp = Vec::new();
        image_webp::WebPEncoder::new(&mut webp).encode(&rgba, 2, 2, image_webp::ColorType::Rgba8).unwrap();
        let ico = icon_from_image(&webp).unwrap();
        assert_eq!((ico[6], ico[7], ico[12]), (2, 2, 32));
        let dib = &ico[22..];
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 4, "colour rows + mask rows");
        // Bottom row first, as BGRA: blue, then see-through white; then red, green.
        assert_eq!(&dib[40..56], &[255, 0, 0, 255, 255, 255, 255, 0, 0, 0, 255, 255, 0, 255, 0, 255]);
        assert_eq!(dib.len(), 40 + 16 + 2 * 4, "plus a 4-byte mask row per row");
        assert_eq!(u32::from_le_bytes(ico[14..18].try_into().unwrap()) as usize, dib.len());

        let mut big = Vec::new();
        image_webp::WebPEncoder::new(&mut big).encode(&vec![0; 300 * 300 * 4], 300, 300, image_webp::ColorType::Rgba8).unwrap();
        assert!(icon_from_image(&big).is_none());
    }

    #[test]
    fn a_name_in_use_by_someone_else_gets_a_number() {
        let dir = std::env::temp_dir().join(format!("fclient-shortcuts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_path(&dir, "Seed RP", |_| false), dir.join("Seed RP.lnk"));
        std::fs::write(dir.join("Seed RP.lnk"), b"someone else's").unwrap();
        assert_eq!(free_path(&dir, "Seed RP", |_| false), dir.join("Seed RP (2).lnk"));
        assert_eq!(free_path(&dir, "Seed RP", |_| true), dir.join("Seed RP.lnk"), "ours is replaced");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
