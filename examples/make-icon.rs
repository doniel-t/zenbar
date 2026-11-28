//! Renders the app icon (`assets/icon/zenbar.svg`) into `assets/icon/zenbar.ico`,
//! which `build.rs` embeds into zenbar.exe (the Start menu, Search and
//! Settings → Apps show it).
//!
//! Run it after changing the SVG:
//!
//! ```text
//! cargo run --example make-icon
//! ```

use resvg::{tiny_skia, usvg};
use std::path::Path;

/// Every size Windows asks for (scaled displays included); each is rendered
/// from the SVG directly instead of being scaled down from a big bitmap.
const SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("icon");
    let svg = std::fs::read(dir.join("zenbar.svg")).expect("read assets/icon/zenbar.svg");
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default()).expect("parse zenbar.svg");
    let images: Vec<(u32, Vec<u8>)> = SIZES.iter().map(|&size| (size, render_png(&tree, size))).collect();
    let ico = ico_file(&images);
    std::fs::write(dir.join("zenbar.ico"), &ico).expect("write zenbar.ico");
    // a preview of the largest size, to look at
    std::fs::write(dir.join("zenbar-256.png"), &images[images.len() - 1].1).expect("write zenbar-256.png");
    println!("wrote assets/icon/zenbar.ico ({} sizes, {} bytes)", images.len(), ico.len());
}

/// The icon at `size` × `size` pixels, as a PNG.
fn render_png(tree: &usvg::Tree, size: u32) -> Vec<u8> {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let scale = size as f32 / tree.size().width();
    resvg::render(tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // tiny-skia stores premultiplied colour; PNG wants it straight
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &rgba,
        size,
        size,
        image::ExtendedColorType::Rgba8,
    )
    .expect("encode png");
    png
}

/// An .ico file holding PNG images (supported by Windows since Vista).
fn ico_file(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    // ICONDIR: reserved, type 1 = icon, image count
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    // one 16-byte ICONDIRENTRY per image, then the image data
    let mut offset = 6 + 16 * images.len();
    for (size, png) in images {
        let side = if *size >= 256 { 0 } else { *size as u8 }; // 0 means 256
        out.extend_from_slice(&[side, side, 0, 0]); // width, height, palette size, reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += png.len();
    }
    for (_, png) in images {
        out.extend_from_slice(png);
    }
    out
}
