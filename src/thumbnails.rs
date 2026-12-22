//! freedesktop.org Thumbnail Managing Standard implementation.
//! https://specifications.freedesktop.org/thumbnail-spec/latest/
//!
//! Caches PNG thumbnails under `$XDG_CACHE_HOME/thumbnails/{normal,large}/<md5(uri)>.png`
//! with `Thumb::URI`, `Thumb::MTime`, `Thumb::Size`, `Thumb::Image::Width`,
//! `Thumb::Image::Height` PNG `tEXt` metadata so other desktop apps reuse ours
//! and we reuse theirs.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView};

use crate::xdg;

const SOFTWARE_TAG: &str = "Folder Lab 0.1.0";
const FAIL_APP_DIR: &str = "folder-lab-0.1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbnailSize {
    /// Up to 128x128 px (`normal/`).
    Normal,
    /// Up to 256x256 px (`large/`).
    Large,
}

impl ThumbnailSize {
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Large => "large",
        }
    }

    pub fn max_dim(self) -> u32 {
        match self {
            Self::Normal => 128,
            Self::Large => 256,
        }
    }
}

pub fn thumbnails_root() -> PathBuf {
    xdg::cache_home().join("thumbnails")
}

/// RFC 1321 MD5 digest formatted as 32 lowercase hex characters.
pub fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5,  9, 14, 20, 5,  9, 14, 20, 5,  9, 14, 20, 5,  9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee,
        0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be,
        0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa,
        0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
        0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
        0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039,
        0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1,
        0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = input.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            let off = i * 4;
            *word = u32::from_le_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }

        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = String::with_capacity(32);
    for word in [a0, b0, c0, d0] {
        for byte in word.to_le_bytes() {
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}

pub fn thumbnail_uri_and_name(path: &Path) -> (String, String) {
    let uri = xdg::file_uri_from_path(path);
    let hash = md5_hex(uri.as_bytes());
    (uri, format!("{hash}.png"))
}

fn read_thumb_metadata(png_path: &Path) -> Option<(Option<String>, Option<i64>)> {
    let file = File::open(png_path).ok()?;
    let decoder = png::Decoder::new(BufReader::new(file));
    let reader = decoder.read_info().ok()?;
    let info = reader.info();
    let mut uri = None;
    let mut mtime = None;
    for chunk in &info.uncompressed_latin1_text {
        match chunk.keyword.as_str() {
            "Thumb::URI" => uri = Some(chunk.text.clone()),
            "Thumb::MTime" => mtime = chunk.text.trim().parse::<i64>().ok(),
            _ => {}
        }
    }
    Some((uri, mtime))
}

fn is_valid_cached_png(png_path: &Path, expected_uri: &str, expected_mtime: i64) -> bool {
    let Some((uri, mtime)) = read_thumb_metadata(png_path) else {
        return false;
    };
    if mtime != Some(expected_mtime) {
        return false;
    }
    if let Some(u) = uri {
        if u != expected_uri {
            return false;
        }
    }
    true
}

fn ensure_thumb_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    Ok(())
}

fn write_thumbnail_png(
    dest: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
    uri: &str,
    mtime: i64,
    size_bytes: u64,
    orig_dims: Option<(u32, u32)>,
) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        ensure_thumb_dir(parent)?;
    }

    let tmp_name = format!(
        "{}.tmp.{}",
        dest.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    );
    let tmp_path = dest.with_file_name(tmp_name);

    {
        let file = File::create(&tmp_path)?;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        let mut encoder = png::Encoder::new(BufWriter::new(file), width.max(1), height.max(1));
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let _ = encoder.add_text_chunk("Thumb::URI".into(), uri.to_string());
        let _ = encoder.add_text_chunk("Thumb::MTime".into(), mtime.to_string());
        let _ = encoder.add_text_chunk("Thumb::Size".into(), size_bytes.to_string());
        if let Some((ow, oh)) = orig_dims {
            let _ = encoder.add_text_chunk("Thumb::Image::Width".into(), ow.to_string());
            let _ = encoder.add_text_chunk("Thumb::Image::Height".into(), oh.to_string());
        }
        let _ = encoder.add_text_chunk("Software".into(), SOFTWARE_TAG.into());

        let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
        writer.write_image_data(rgba).map_err(std::io::Error::other)?;
    }

    fs::rename(&tmp_path, dest)
}

fn render_svg_thumbnail(path: &Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>, (u32, u32))> {
    let data = fs::read(path).ok()?;
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&data, &opt).ok()?;
    let size = tree.size();
    let ow = size.width().max(1.0);
    let oh = size.height().max(1.0);
    let scale = (max_dim as f32 / ow.max(oh)).min(1.0);
    let tw = ((ow * scale).round() as u32).max(1);
    let th = ((oh * scale).round() as u32).max(1);

    let mut pixmap = resvg::tiny_skia::Pixmap::new(tw, th)?;
    let transform = resvg::tiny_skia::Transform::from_scale(tw as f32 / ow, th as f32 / oh);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA to unpremultiplied RGBA for standard PNG.
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = (((px[0] as u32 * 255) / a).min(255)) as u8;
            px[1] = (((px[1] as u32 * 255) / a).min(255)) as u8;
            px[2] = (((px[2] as u32 * 255) / a).min(255)) as u8;
        }
    }
    Some((tw, th, rgba, (ow.round() as u32, oh.round() as u32)))
}

fn can_generate_natively(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "svg")
}

fn generate_rgba_thumbnail(path: &Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>, (u32, u32))> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "svg" {
        return render_svg_thumbnail(path, max_dim);
    }
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
        return None;
    }

    let img = image::open(path).ok()?;
    let (ow, oh) = img.dimensions();
    let resized: DynamicImage = if ow > max_dim || oh > max_dim {
        img.resize(max_dim, max_dim, FilterType::Lanczos3)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw(), (ow, oh)))
}

fn is_video_path(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "mp4" | "mkv" | "avi" | "webm" | "mov" | "wmv" | "flv" | "m4v" | "3gp" | "mpg" | "mpeg"
    )
}

fn generate_video_thumbnail_with_ffmpeg(path: &Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    if !is_video_path(path) {
        return None;
    }
    let tmp = std::env::temp_dir().join(format!(
        "folder_lab_vthumb_{}_{}.png",
        std::process::id(),
        xdg::now_unix_secs()
    ));
    let status = std::process::Command::new("ffmpegthumbnailer")
        .arg("-i")
        .arg(path)
        .arg("-o")
        .arg(&tmp)
        .arg("-s")
        .arg(max_dim.to_string())
        .status()
        .ok()?;
    if !status.success() {
        let _ = fs::remove_file(&tmp);
        return None;
    }
    let img = image::open(&tmp).ok();
    let _ = fs::remove_file(&tmp);
    let rgba = img?.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw()))
}

pub fn get_or_create_thumbnail_in(
    path: &Path,
    size: ThumbnailSize,
    cache_root: &Path,
) -> Option<PathBuf> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    // Spec: do not thumbnail files inside the thumbnail cache itself.
    if let (Ok(p_canon), Ok(r_canon)) = (fs::canonicalize(path), fs::canonicalize(cache_root)) {
        if p_canon.starts_with(&r_canon) {
            return None;
        }
    } else if path.starts_with(cache_root) {
        return None;
    }

    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (uri, file_name) = thumbnail_uri_and_name(path);
    let thumb_path = cache_root.join(size.dir_name()).join(&file_name);

    // 1. Reuse existing valid thumbnail (created by Folder Lab or another desktop app).
    if thumb_path.is_file() && is_valid_cached_png(&thumb_path, &uri, mtime) {
        return Some(thumb_path);
    }

    // Only attempt generation for formats we decode natively.
    if !can_generate_natively(path) {
        return None;
    }

    // Avoid repeatedly failing on corrupt files with the same mtime.
    let fail_path = cache_root.join("fail").join(FAIL_APP_DIR).join(&file_name);
    if fail_path.is_file() && is_valid_cached_png(&fail_path, &uri, mtime) {
        return None;
    }

    if let Some((w, h, rgba, orig_dims)) = generate_rgba_thumbnail(path, size.max_dim()) {
        if write_thumbnail_png(
            &thumb_path,
            w,
            h,
            &rgba,
            &uri,
            mtime,
            meta.len(),
            Some(orig_dims),
        )
        .is_ok()
        {
            return Some(thumb_path);
        }
    } else {
        // Spec: fail marker is an empty 1x1 transparent PNG with Thumb::URI + Thumb::MTime.
        let _ = write_thumbnail_png(&fail_path, 1, 1, &[0, 0, 0, 0], &uri, mtime, meta.len(), None);
    }

    None
}

/// Returns a cached or newly generated PNG thumbnail path in `$XDG_CACHE_HOME/thumbnails`.
#[allow(dead_code)]
pub fn get_or_create_thumbnail(path: &Path, size: ThumbnailSize) -> Option<PathBuf> {
    get_or_create_thumbnail_in(path, size, &thumbnails_root())
}

/// Finds the highest-resolution cached thumbnail (preferring `large/` 256px over
/// `normal/` 128px, and generating via `ffmpegthumbnailer` for videos if missing),
/// then downscales cleanly in software with `Lanczos3` to `target_px` so Slint's
/// GPU renderer does not produce blocky downscaling artifacts at small icon sizes.
pub fn load_thumbnail_rgba_for_display_in(
    path: &Path,
    target_px: u32,
    cache_root: &Path,
) -> Option<(u32, u32, Vec<u8>)> {
    let target_px = target_px.clamp(24, 256);
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (uri, file_name) = thumbnail_uri_and_name(path);

    let large_path = cache_root.join(ThumbnailSize::Large.dir_name()).join(&file_name);
    let normal_path = cache_root.join(ThumbnailSize::Normal.dir_name()).join(&file_name);

    let thumb_path = if large_path.is_file() && is_valid_cached_png(&large_path, &uri, mtime) {
        Some(large_path)
    } else if is_video_path(path) {
        if let Some((w, h, rgba)) = generate_video_thumbnail_with_ffmpeg(path, 256) {
            if write_thumbnail_png(
                &large_path,
                w,
                h,
                &rgba,
                &uri,
                mtime,
                meta.len(),
                None,
            )
            .is_ok()
            {
                Some(large_path)
            } else {
                None
            }
        } else if normal_path.is_file() && is_valid_cached_png(&normal_path, &uri, mtime) {
            Some(normal_path)
        } else {
            None
        }
    } else if normal_path.is_file() && is_valid_cached_png(&normal_path, &uri, mtime) {
        Some(normal_path)
    } else {
        let size = if target_px > 128 {
            ThumbnailSize::Large
        } else {
            ThumbnailSize::Normal
        };
        get_or_create_thumbnail_in(path, size, cache_root)
    }?;

    let img = image::open(&thumb_path).ok()?;
    let (w, h) = img.dimensions();
    let final_img = if w > target_px || h > target_px {
        img.resize(target_px, target_px, FilterType::Lanczos3)
    } else {
        img
    };
    let rgba = final_img.to_rgba8();
    let (fw, fh) = rgba.dimensions();
    Some((fw, fh, rgba.into_raw()))
}

pub fn load_thumbnail_rgba_for_display(path: &Path, target_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    load_thumbnail_rgba_for_display_in(path, target_px, &thumbnails_root())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_matches_rfc1321_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(b"file:///home/jens/photos/me.png"),
            "c6ee772d9e49320e97ec29a7eb5b1697"
        );
    }

    #[test]
    fn thumbnail_creates_valid_png_with_xdg_metadata_and_reuses_cache() {
        let root = std::env::temp_dir().join(format!("folder_lab_thumb_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cache = root.join("cache/thumbnails");
        let src_dir = root.join("pics");
        fs::create_dir_all(&src_dir).unwrap();

        let src_png = src_dir.join("sample image.png");
        let img = image::RgbaImage::from_fn(300, 150, |x, _| {
            if x < 150 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        });
        img.save(&src_png).unwrap();

        let thumb = get_or_create_thumbnail_in(&src_png, ThumbnailSize::Normal, &cache).unwrap();
        assert!(thumb.starts_with(cache.join("normal")));
        assert!(thumb.extension().and_then(|e| e.to_str()) == Some("png"));

        let (uri, mtime) = read_thumb_metadata(&thumb).unwrap();
        let expected_uri = xdg::file_uri_from_path(&src_png);
        assert_eq!(uri.as_deref(), Some(expected_uri.as_str()));
        assert!(mtime.is_some());

        let (tw, th) = image::image_dimensions(&thumb).unwrap();
        assert_eq!((tw, th), (128, 64));

        // Never thumbnail files inside the thumbnail cache itself.
        assert!(get_or_create_thumbnail_in(&thumb, ThumbnailSize::Normal, &cache).is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn thumbnail_records_fail_marker_for_corrupt_image() {
        let root = std::env::temp_dir().join(format!("folder_lab_thumb_fail_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cache = root.join("cache/thumbnails");
        let src_dir = root.join("pics");
        fs::create_dir_all(&src_dir).unwrap();

        let corrupt = src_dir.join("broken.png");
        fs::write(&corrupt, b"not a valid png").unwrap();

        assert!(get_or_create_thumbnail_in(&corrupt, ThumbnailSize::Normal, &cache).is_none());
        let (_, name) = thumbnail_uri_and_name(&corrupt);
        assert!(cache.join("fail").join(FAIL_APP_DIR).join(name).is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn display_thumbnail_downscales_smoothly_to_target_px() {
        let root = std::env::temp_dir().join(format!("folder_lab_thumb_disp_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cache = root.join("cache/thumbnails");
        let src_dir = root.join("pics");
        fs::create_dir_all(&src_dir).unwrap();

        let src_png = src_dir.join("wide.png");
        let img = image::RgbaImage::from_fn(400, 200, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, 128, 255])
        });
        img.save(&src_png).unwrap();

        let (w, h, rgba) = load_thumbnail_rgba_for_display_in(&src_png, 48, &cache).unwrap();
        assert_eq!((w, h), (48, 24));
        assert_eq!(rgba.len(), (w * h * 4) as usize);

        let _ = fs::remove_dir_all(&root);
    }
}
