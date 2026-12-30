//! Знімок екрана в буфері обміну: забрати його звідти файлом і покласти отриманий.
use crate::lang::tr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Shot { pub path: PathBuf, /// Зменшений, щоб показати в чаті.
    pub small: egui::ColorImage }
/// Найбільший знімок: чотири екрани 8K. Більше схоже на спробу зайняти всю пам'ять.
const MOST: u64 = 7680 * 4320 * 4;

/// Малюнок із буфера стає файлом PNG у приватній теці khort.
pub fn take(dir: &Path) -> Option<Shot> {
    let i = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let (w, h) = (i.width, i.height);
    if w == 0 || h == 0 || (w * h) as u64 > MOST || i.bytes.len() < w * h * 4 { return None; }
    std::fs::create_dir_all(dir).ok()?;
    let t = khort_core::engine::now() as i64 + crate::ui::offset();
    let (y, m, d) = crate::ui::date(t);
    let s = t.rem_euclid(86400);
    let base = format!("{} {y}-{m:02}-{d:02} {:02}-{:02}-{:02}", tr("Знімок екрана"), s / 3600, s / 60 % 60, s % 60);
    let path = (1..).map(|n| dir.join(if n == 1 { format!("{base}.png") } else { format!("{base} ({n}).png") })).find(|p| !p.exists())?;
    if let Err(e) = save(&path, w, h, &i.bytes) { eprintln!("{e}"); let _ = std::fs::remove_file(&path); return None; }
    let k = (w.max(h)).div_ceil(320).max(1);
    let (a, b) = ((w / k).max(1), (h / k).max(1));
    let px = (0..b).flat_map(|y| (0..a).map(move |x| (x, y))).map(|(x, y)| { let o = (y * k * w + x * k) * 4; egui::Color32::from_rgb(i.bytes[o], i.bytes[o + 1], i.bytes[o + 2]) }).collect();
    Some(Shot { path, small: egui::ColorImage::new([a, b], px) })
}
fn save(p: &Path, w: usize, h: usize, b: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    // Windows інколи кладе знімок із нульовою прозорістю: тоді він був би невидимий.
    let b = &b[..w * h * 4];
    let clear = b.chunks_exact(4).all(|c| c[3] == 0);
    let rgb: Vec<u8> = if clear { b.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2], 255]).collect() } else { b.to_vec() };
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(p)?), w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Fast);
    let mut w = e.write_header()?;
    w.write_image_data(&rgb)?;
    Ok(w.finish()?)
}
/// Чи це знімок екрана, судячи з назви: наш, Windows, Android, Mac чи GNOME.
pub fn is(p: &Path) -> bool {
    let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    n.ends_with(".png") && ["Знімок екрана", "Screenshot", "Screen Shot"].iter().any(|s| n.starts_with(&s.to_lowercase()))
}
/// Покласти отриманий знімок у буфер обміну.
pub fn put(p: &Path) -> bool {
    // У Linux вміст буфера живе, поки живе той, хто його поклав.
    static KEEP: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);
    let Some((w, h, b)) = load(p) else { return false };
    let mut g = KEEP.lock().unwrap();
    if g.is_none() { *g = arboard::Clipboard::new().ok(); }
    g.as_mut().is_some_and(|c| c.set_image(arboard::ImageData { width: w, height: h, bytes: b.into() }).is_ok())
}
fn load(p: &Path) -> Option<(usize, usize, Vec<u8>)> {
    let mut d = png::Decoder::new_with_limits(std::io::BufReader::new(std::fs::File::open(p).ok()?), png::Limits { bytes: 64 << 20 });
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = d.read_info().ok()?;
    let (w, h) = r.info().size();
    if w as u64 * h as u64 > MOST { return None; }
    let mut b = vec![0; r.output_buffer_size()?];
    let i = r.next_frame(&mut b).ok()?;
    b.truncate(i.buffer_size());
    let b = match i.color_type { png::ColorType::Rgba => b, png::ColorType::GrayscaleAlpha => b.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(), _ => return None };
    (b.len() == w as usize * h as usize * 4).then_some((w as usize, h as usize, b))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shot_survives_the_trip() {
        let p = std::env::temp_dir().join(format!("Screenshot {}.png", std::process::id()));
        let b: Vec<u8> = (0..7 * 5 * 4).map(|i| if i % 4 == 3 { 0 } else { i as u8 }).collect();
        save(&p, 7, 5, &b).unwrap();
        let (w, h, c) = load(&p).unwrap();
        assert!(w == 7 && h == 5 && c[0] == b[0] && c[3] == 255 && is(&p));
        std::fs::write(&p, b"not a picture").unwrap();
        assert!(load(&p).is_none());
        std::fs::remove_file(&p).unwrap();
        assert!(is(Path::new("Знімок екрана (12).png")) && !is(Path::new("звіт.png")) && !is(Path::new("screenshot.exe")));
    }
}
