use bevy::prelude::*;
use ktx2::{Format, Header, Index, LevelIndex, dfd::{Basic, Block}};
use std::ops::Range;

const ALIGNMENT: usize = 16;

/// A KTX2 file with its header, level index and data format descriptor
/// written, and room for each mip level's data at `levels`.
pub struct Container {
    pub bytes: Vec<u8>,
    pub levels: Vec<Range<usize>>,
}

pub fn container(format: Format, width: u32, height: u32, sizes: &[usize]) -> Result<Container, BevyError> {
    let (basic, type_size) = Basic::from_format(format).map_err(|error| format!("Unsupported texture format {format:?}: {error:?}"))?;
    let descriptor = Block::Basic(basic).to_vec();
    let descriptor_offset = Header::LENGTH + sizes.len() * LevelIndex::LENGTH;
    let descriptor_length = 4 + descriptor.len();
    let mut indices = vec![LevelIndex { byte_offset: 0, byte_length: 0, uncompressed_byte_length: 0 }; sizes.len()];
    let mut length = descriptor_offset + descriptor_length;
    for level in (0..sizes.len()).rev() {
        length = length.next_multiple_of(ALIGNMENT);
        indices[level] = LevelIndex { byte_offset: length as u64, byte_length: sizes[level] as u64, uncompressed_byte_length: sizes[level] as u64 };
        length += sizes[level];
    }
    let mut bytes = vec![0; length];
    let header = Header {
        format: Some(format),
        type_size,
        pixel_width: width,
        pixel_height: height,
        pixel_depth: 0,
        layer_count: 0,
        face_count: 1,
        level_count: sizes.len() as u32,
        supercompression_scheme: None,
        index: Index {
            dfd_byte_offset: descriptor_offset as u32,
            dfd_byte_length: descriptor_length as u32,
            kvd_byte_offset: 0,
            kvd_byte_length: 0,
            sgd_byte_offset: 0,
            sgd_byte_length: 0,
        },
    };
    bytes[..Header::LENGTH].copy_from_slice(&header.as_bytes());
    for (level, index) in indices.iter().enumerate() {
        bytes[Header::LENGTH + level * LevelIndex::LENGTH..][..LevelIndex::LENGTH].copy_from_slice(&index.as_bytes());
    }
    bytes[descriptor_offset..descriptor_offset + 4].copy_from_slice(&(descriptor_length as u32).to_le_bytes());
    bytes[descriptor_offset + 4..descriptor_offset + descriptor_length].copy_from_slice(&descriptor);
    let levels = indices.iter().map(|index| index.byte_offset as usize..(index.byte_offset + index.byte_length) as usize).collect();
    return Ok(Container { bytes, levels });
}
