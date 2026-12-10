use basisu::{DecodeFlags, SourceFormat, TargetFormat, Transcoder};
use bevy::{image::CompressedImageFormats, prelude::*};
use ktx2::{Format, Reader, TransferFunction};
use super::container::container;

pub fn transcode(data: &[u8], formats: CompressedImageFormats) -> Result<Vec<u8>, BevyError> {
    let reader = Reader::new(data).map_err(|error| format!("Invalid KTX2 texture: {error:?}"))?;
    let transcoder = Transcoder::new(data).map_err(|error| format!("Invalid Basis Universal texture: {error:?}"))?;
    if !matches!(transcoder.source_format(), SourceFormat::Etc1s | SourceFormat::UastcLdr) {
        return Err(format!("Unsupported Basis Universal format {:?}", transcoder.source_format()).into());
    }
    if transcoder.layer_count() > 1 || transcoder.face_count() > 1 || transcoder.is_video() {
        return Err("Only 2D Basis Universal textures are supported".into());
    }
    let (width, height) = transcoder.base_dimensions();
    let target = target_format(&transcoder, formats);
    let format = texture_format(target, reader.transfer_function() == Some(TransferFunction::SRGB));
    let mut sizes = Vec::with_capacity(transcoder.level_count() as usize);
    for level in 0..transcoder.level_count() {
        sizes.push(transcoder.output_size(level, target).map_err(|error| format!("Invalid Basis Universal level {level}: {error:?}"))?);
    }
    let mut file = container(format, width, height, &sizes)?;
    for (level, range) in file.levels.iter().enumerate() {
        transcoder.transcode_into(level as u32, target, DecodeFlags::HIGH_QUALITY, &mut file.bytes[range.clone()]).map_err(|error| format!("Could not transcode level {level} to {target:?}: {error:?}"))?;
    }
    return Ok(file.bytes);
}

fn target_format(transcoder: &Transcoder, formats: CompressedImageFormats) -> TargetFormat {
    let (width, height) = transcoder.base_dimensions();
    if width % 4 != 0 || height % 4 != 0 {
        return TargetFormat::Rgba32;
    }
    let etc2 = if transcoder.has_alpha() { TargetFormat::Etc2Rgba } else { TargetFormat::Etc1Rgb };
    let candidates = match transcoder.source_format() {
        SourceFormat::Etc1s => [(etc2, CompressedImageFormats::ETC2), (TargetFormat::Bc7Rgba, CompressedImageFormats::BC), (TargetFormat::Astc4x4Rgba, CompressedImageFormats::ASTC_LDR)],
        _ => [(TargetFormat::Astc4x4Rgba, CompressedImageFormats::ASTC_LDR), (TargetFormat::Bc7Rgba, CompressedImageFormats::BC), (etc2, CompressedImageFormats::ETC2)],
    };
    return candidates.into_iter().find(|(target, required)| formats.contains(*required) && transcoder.supports(*target)).map(|(target, _)| target).unwrap_or(TargetFormat::Rgba32);
}

fn texture_format(target: TargetFormat, srgb: bool) -> Format {
    return match (target, srgb) {
        (TargetFormat::Astc4x4Rgba, false) => Format::ASTC_4x4_UNORM_BLOCK,
        (TargetFormat::Astc4x4Rgba, true) => Format::ASTC_4x4_SRGB_BLOCK,
        (TargetFormat::Bc7Rgba, false) => Format::BC7_UNORM_BLOCK,
        (TargetFormat::Bc7Rgba, true) => Format::BC7_SRGB_BLOCK,
        (TargetFormat::Etc2Rgba, false) => Format::ETC2_R8G8B8A8_UNORM_BLOCK,
        (TargetFormat::Etc2Rgba, true) => Format::ETC2_R8G8B8A8_SRGB_BLOCK,
        (TargetFormat::Etc1Rgb, false) => Format::ETC2_R8G8B8_UNORM_BLOCK,
        (TargetFormat::Etc1Rgb, true) => Format::ETC2_R8G8B8_SRGB_BLOCK,
        (_, false) => Format::R8G8B8A8_UNORM,
        (_, true) => Format::R8G8B8A8_SRGB,
    };
}
