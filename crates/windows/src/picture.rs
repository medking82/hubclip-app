//! Between PNG, which the history keeps, and the bitmaps Windows programs use.
use anyhow::{Context, Result, ensure};
use std::io::Cursor;

/// A 32-bit image 16384 on each side; more is no screenshot.
const LIMIT: usize = 1 << 30;
const HEADER: usize = 40;

/// `pixels` are blue, green, red and one unused byte, from the top row down.
pub fn to_png(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>> {
    let rgb: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header()?.write_image_data(&rgb)?;
    Ok(out)
}

/// A device-independent bitmap, as `CF_DIB` holds it. Programs that take one
/// know no transparency, so that becomes white.
pub fn to_dib(file: &[u8]) -> Result<Vec<u8>> {
    let mut decoder =
        png::Decoder::new_with_limits(Cursor::new(file), png::Limits { bytes: LIMIT });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let size = reader.output_buffer_size().context("too large")?;
    ensure!(size <= LIMIT, "too large");
    let mut image = vec![0; size];
    let info = reader.next_frame(&mut image)?;
    image.truncate(info.buffer_size());

    let (width, height) = (info.width as usize, info.height as usize);
    ensure!(width * height * 4 <= LIMIT, "too large");
    let mut dib = Vec::with_capacity(HEADER + width * height * 4);
    dib.extend((HEADER as u32).to_le_bytes());
    dib.extend((info.width as i32).to_le_bytes());
    dib.extend((info.height as i32).to_le_bytes());
    dib.extend(1u16.to_le_bytes()); // One plane.
    dib.extend(32u16.to_le_bytes());
    dib.extend([0; 24]); // Uncompressed; the rest may be zero.
    let samples = info.color_type.samples();
    for row in image.chunks_exact(info.line_size).rev() {
        for p in row[..width * samples].chunks_exact(samples) {
            let (rgb, alpha) = match *p {
                [v] => ([v; 3], 255),
                [v, a] => ([v; 3], a),
                [r, g, b] => ([r, g, b], 255),
                [r, g, b, a] => ([r, g, b], a),
                _ => unreachable!("PNG has one to four samples"),
            };
            let [r, g, b] = rgb.map(|v| over_white(v, alpha));
            dib.extend([b, g, r, 255]);
        }
    }
    Ok(dib)
}

fn over_white(value: u8, alpha: u8) -> u8 {
    let (v, a) = (u32::from(value), u32::from(alpha));
    ((v * a + 255 * (255 - a) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_colours_and_rows_in_place() {
        // Red and green over blue and white, blue first.
        let pixels = [
            0, 0, 255, 0, 0, 255, 0, 0, //
            255, 0, 0, 0, 255, 255, 255, 0,
        ];
        let dib = to_dib(&to_png(2, 2, &pixels).unwrap()).unwrap();
        assert_eq!(dib.len(), HEADER + 16);
        assert_eq!(dib[4..12], [2, 0, 0, 0, 2, 0, 0, 0]);
        // A bitmap starts with the bottom row.
        assert_eq!(dib[HEADER..HEADER + 4], [255, 0, 0, 255]);
        assert_eq!(dib[HEADER + 8..HEADER + 12], [0, 0, 255, 255]);
    }

    #[test]
    fn what_shows_through_becomes_white() {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[9, 9, 9, 0, 0, 0, 0, 128])
            .unwrap();
        writer.finish().unwrap();
        let dib = to_dib(&file).unwrap();
        assert_eq!(dib[HEADER..], [255, 255, 255, 255, 127, 127, 127, 255]);
        assert!(to_dib(b"not a png").is_err());
    }
}
