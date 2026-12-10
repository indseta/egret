use bevy::{asset::RenderAssetUsages, image::{CompressedImageFormats, ImageSampler, ImageType}, prelude::*, render::render_resource::TextureFormat};
use ktx2::Format;
use std::sync::LazyLock;
use super::container::container;

const MAXIMUM_ALPHA_SCALE: f32 = 8.0;

static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| std::array::from_fn(|value| srgb_to_linear(value as f32 / 255.0)));

/// How a texture's mip levels are averaged: color textures in linear light,
/// normal maps as unit vectors, and other data textures as plain numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Usage {
    Color,
    Normal,
    Data,
}

/// Decodes a PNG or JPEG texture the way Bevy does and writes it as an
/// uncompressed KTX2 file with every mip level. `None` leaves the texture to
/// Bevy's glTF loader, for images that do not decode to 8 bits per channel.
pub fn mipmapped(data: &[u8], mime_type: &str, usage: Usage, cutoff: Option<f32>) -> Result<Option<Vec<u8>>, BevyError> {
    let srgb = usage == Usage::Color;
    let Ok(image) = Image::from_buffer(data, ImageType::MimeType(mime_type), CompressedImageFormats::NONE, srgb, ImageSampler::Default, RenderAssetUsages::default()) else {
        return Ok(None);
    };
    if !matches!(image.texture_descriptor.format, TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb) {
        return Ok(None);
    }
    let (width, height) = (image.width(), image.height());
    let Some(pixels) = image.data else { return Ok(None); };
    if width.max(height) < 2 || pixels.len() != width as usize * height as usize * 4 {
        return Ok(None);
    }
    let levels = mip_levels(pixels, width as usize, height as usize, usage, cutoff);
    let sizes: Vec<usize> = levels.iter().map(Vec::len).collect();
    let mut file = container(if srgb { Format::R8G8B8A8_SRGB } else { Format::R8G8B8A8_UNORM }, width, height, &sizes)?;
    for (range, level) in file.levels.iter().zip(&levels) {
        file.bytes[range.clone()].copy_from_slice(level);
    }
    return Ok(Some(file.bytes));
}

/// The full mip chain of an RGBA8 image, down to 1x1. With an alpha cutoff,
/// as alpha masked materials have, every level keeps the share of pixels at
/// or above the cutoff that the full-size image has, so cut-outs such as
/// leaves keep their shape with distance.
pub fn mip_levels(pixels: Vec<u8>, width: usize, height: usize, usage: Usage, cutoff: Option<f32>) -> Vec<Vec<u8>> {
    let share = cutoff.map(|cutoff| covered(&pixels, cutoff) as f32 / (width * height) as f32);
    let mut levels = vec![pixels];
    let mut unscaled: Option<Vec<u8>> = None;
    let (mut width, mut height) = (width, height);
    while width > 1 || height > 1 {
        let (next_width, next_height) = ((width / 2).max(1), (height / 2).max(1));
        let previous = unscaled.as_deref().unwrap_or_else(|| levels.last().map(Vec::as_slice).unwrap_or_default());
        let next = halve(previous, (width, height), (next_width, next_height), usage, cutoff.is_some());
        match (cutoff, share) {
            (Some(cutoff), Some(share)) => {
                levels.push(scale_alpha(&next, share, cutoff));
                unscaled = Some(next);
            }
            _ => levels.push(next),
        }
        (width, height) = (next_width, next_height);
    }
    return levels;
}

fn halve(pixels: &[u8], (width, height): (usize, usize), (next_width, next_height): (usize, usize), usage: Usage, weighted: bool) -> Vec<u8> {
    let columns = taps(width, next_width);
    let rows = taps(height, next_height);
    let mut output = Vec::with_capacity(next_width * next_height * 4);
    for row in &rows {
        for column in &columns {
            let mut plain = [0.0; 3];
            let mut premultiplied = [0.0; 3];
            let mut alpha = 0.0;
            for &(y, row_weight) in row {
                for &(x, column_weight) in column {
                    let weight = row_weight * column_weight;
                    let pixel = &pixels[(y * width + x) * 4..][..4];
                    let opacity = pixel[3] as f32 / 255.0;
                    for channel in 0..3 {
                        let value = decode(pixel[channel], usage);
                        plain[channel] += value * weight;
                        premultiplied[channel] += value * opacity * weight;
                    }
                    alpha += opacity * weight;
                }
            }
            let mut color = if weighted && alpha > 0.0 { premultiplied.map(|value| value / alpha) } else { plain };
            if usage == Usage::Normal {
                let length = color.iter().map(|value| value * value).sum::<f32>().sqrt();
                color = if length > 1e-6 { color.map(|value| value / length) } else { [0.0, 0.0, 1.0] };
            }
            output.extend(color.map(|value| encode(value, usage)));
            output.push(to_byte(alpha));
        }
    }
    return output;
}

/// The source pixels and weights that each of `count` pixels averages over
/// `size` pixels, which for odd sizes covers parts of three.
fn taps(size: usize, count: usize) -> Vec<Vec<(usize, f32)>> {
    let step = size as f32 / count as f32;
    return (0..count).map(|index| {
        let low = index as f32 * step;
        let high = low + step;
        return (low.floor() as usize..(high.ceil() as usize).min(size)).filter_map(|source| {
            let weight = ((source + 1) as f32).min(high) - (source as f32).max(low);
            return (weight > 0.0).then_some((source, weight / step));
        }).collect();
    }).collect();
}

fn covered(pixels: &[u8], cutoff: f32) -> usize {
    return pixels.chunks_exact(4).filter(|pixel| pixel[3] as f32 / 255.0 >= cutoff).count();
}

fn scale_alpha(pixels: &[u8], share: f32, cutoff: f32) -> Vec<u8> {
    let scale = alpha_scale(pixels, share, cutoff);
    let mut output = pixels.to_vec();
    for pixel in output.chunks_exact_mut(4) {
        pixel[3] = (pixel[3] as f32 * scale).round().min(255.0) as u8;
    }
    return output;
}

/// The alpha scale that brings as close to `share` of the pixels to the
/// cutoff or above as the level's alpha values allow.
fn alpha_scale(pixels: &[u8], share: f32, cutoff: f32) -> f32 {
    if share == 0.0 {
        return 1.0;
    }
    let mut counts = [0usize; 256];
    for pixel in pixels.chunks_exact(4) {
        counts[pixel[3] as usize] += 1;
    }
    let target = share * (pixels.len() / 4) as f32;
    let mut above = 0;
    let mut best = (f32::MAX, 255);
    for value in (1..256).rev() {
        above += counts[value];
        let error = (above as f32 - target).abs();
        if error < best.0 {
            best = (error, value);
        }
    }
    return ((cutoff + 0.5 / 255.0) / (best.1 as f32 / 255.0)).min(MAXIMUM_ALPHA_SCALE);
}

fn decode(value: u8, usage: Usage) -> f32 {
    return match usage {
        Usage::Color => LINEAR[value as usize],
        Usage::Normal => value as f32 / 255.0 * 2.0 - 1.0,
        Usage::Data => value as f32 / 255.0,
    };
}

fn encode(value: f32, usage: Usage) -> u8 {
    return to_byte(match usage {
        Usage::Color => linear_to_srgb(value),
        Usage::Normal => (value + 1.0) / 2.0,
        Usage::Data => value,
    });
}

fn to_byte(value: f32) -> u8 {
    return (value.clamp(0.0, 1.0) * 255.0).round() as u8;
}

fn srgb_to_linear(value: f32) -> f32 {
    return if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
}

fn linear_to_srgb(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    return if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: usize, height: usize, pixel: [u8; 4]) -> Vec<u8> {
        return pixel.repeat(width * height);
    }

    #[test]
    fn chains_go_down_to_one_pixel() {
        let levels = mip_levels(solid(6, 3, [10, 20, 30, 255]), 6, 3, Usage::Data, None);
        assert_eq!(levels.iter().map(|level| level.len() / 4).collect::<Vec<_>>(), [18, 3, 1]);
        assert!(levels.iter().all(|level| level.chunks_exact(4).all(|pixel| pixel == [10, 20, 30, 255])));
    }

    #[test]
    fn colors_average_in_linear_light() {
        let mut pixels = solid(2, 1, [0, 0, 0, 255]);
        pixels[4..8].copy_from_slice(&[255, 255, 255, 255]);
        let color = mip_levels(pixels.clone(), 2, 1, Usage::Color, None);
        let data = mip_levels(pixels, 2, 1, Usage::Data, None);
        assert_eq!(color[1], [188, 188, 188, 255]);
        assert_eq!(data[1], [128, 128, 128, 255]);
    }

    #[test]
    fn normals_stay_unit_length() {
        let mut pixels = solid(2, 1, [255, 128, 128, 255]);
        pixels[4..8].copy_from_slice(&[128, 128, 255, 255]);
        let level = &mip_levels(pixels, 2, 1, Usage::Normal, None)[1];
        let vector: Vec<f32> = level[..3].iter().map(|&value| value as f32 / 255.0 * 2.0 - 1.0).collect();
        assert!((vector.iter().map(|value| value * value).sum::<f32>().sqrt() - 1.0).abs() < 0.02, "{vector:?}");
        assert!((vector[0] - vector[2]).abs() < 0.02, "{vector:?}");
    }

    #[test]
    fn odd_sizes_weigh_every_source_pixel() {
        assert_eq!(taps(3, 1), vec![vec![(0, 1.0 / 3.0), (1, 1.0 / 3.0), (2, 1.0 / 3.0)]]);
        assert_eq!(taps(5, 2), vec![vec![(0, 0.4), (1, 0.4), (2, 0.2)], vec![(2, 0.2), (3, 0.4), (4, 0.4)]]);
        assert_eq!(taps(4, 2), vec![vec![(0, 0.5), (1, 0.5)], vec![(2, 0.5), (3, 0.5)]]);
    }

    #[test]
    fn masked_cutouts_keep_their_coverage() {
        let size = 32;
        let pixels: Vec<u8> = (0..size * size).flat_map(|index| {
            let (x, y) = (index % size, index / size);
            let alpha = 130 + ((x * 7 + y * 13) * 37 % 126) as u8;
            return if (x + y) % 4 == 0 { [40, 160, 40, alpha] } else { [255, 255, 255, 0] };
        }).collect();
        let share = covered(&pixels, 0.5) as f32 / (size * size) as f32;
        let plain = mip_levels(pixels.clone(), size, size, Usage::Color, None);
        let masked = mip_levels(pixels, size, size, Usage::Color, Some(0.5));
        for (plain, masked) in plain[1..4].iter().zip(&masked[1..4]) {
            let coverage = |level: &Vec<u8>| covered(level, 0.5) as f32 / (level.len() / 4) as f32;
            assert!((coverage(masked) - share).abs() < 0.07, "{} instead of {share}", coverage(masked));
            assert!((coverage(plain) - share).abs() > (coverage(masked) - share).abs());
            assert!(masked.chunks_exact(4).filter(|pixel| pixel[3] > 0).all(|pixel| pixel[..3] == [40, 160, 40]));
        }
    }
}
