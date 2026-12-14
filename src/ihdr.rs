use crate::decoder::ChunkLayout;
use anyhow::{Result, bail};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

#[derive(Debug)]
pub struct IHDRChunk {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub color_type: u8,
    pub compression_method: u8,
    pub filter_method: u8,
    pub interlace_method: u8,
}

impl IHDRChunk {
    pub fn bits_per_pixel(&self) -> u8 {
        let samples_per_pixel = match self.color_type {
            0 => 1,
            2 => 3,
            3 => 1,
            4 => 2,
            6 => 4,
            _ => unreachable!(),
        };

        let bits_per_pixel = samples_per_pixel * self.bit_depth;

        return bits_per_pixel;
    }

    pub fn scanline_data_size(&self, width: u64) -> u64 {
        (width * self.bits_per_pixel() as u64 + 7) / 8
    }
}

pub fn parse_ihdr(parsed_chunks: &[ChunkLayout], file: &mut File) -> Result<IHDRChunk> {
    let chunk = &parsed_chunks[0];

    if chunk.chunk_type != [b'I', b'H', b'D', b'R'] {
        bail!("Invalid image expected first chunk to be IHDR");
    }

    for i in 1..parsed_chunks.len() {
        if parsed_chunks[i].chunk_type == [b'I', b'H', b'D', b'R'] {
            bail!("Invalid image found more than one IHDR chunk");
        }
    }

    if chunk.chunk_length != 13 {
        bail!("Invalid IHDR expected size to be 13 bytes");
    }

    let Some(chunk_data_offset) = chunk.chunk_data_offset else {
        bail!("IHDR chunk is missing its data offset");
    };

    let mut ihdr_buffer = [0; 13];
    file.seek(SeekFrom::Start(chunk_data_offset))?;
    file.read_exact(&mut ihdr_buffer)?;

    let ihdr_chunk = IHDRChunk {
        width: u32::from_be_bytes(ihdr_buffer[0..4].try_into()?),
        height: u32::from_be_bytes(ihdr_buffer[4..8].try_into()?),
        bit_depth: ihdr_buffer[8],
        color_type: ihdr_buffer[9],
        compression_method: ihdr_buffer[10],
        filter_method: ihdr_buffer[11],
        interlace_method: ihdr_buffer[12],
    };

    validate_ihdr(&ihdr_chunk)?;

    Ok(ihdr_chunk)
}

fn validate_ihdr(ihdr_chunk: &IHDRChunk) -> Result<()> {
    if ihdr_chunk.width == 0 {
        bail!("Invalid IHDR expected width to be greater than 0");
    }

    if ihdr_chunk.width > (1 << 31) - 1 {
        bail!("Invalid IHDR width exceeds max dimension");
    }

    if ihdr_chunk.height == 0 {
        bail!("Invalid IHDR expected height to be greater than 0");
    }

    if ihdr_chunk.height > (1 << 31) - 1 {
        bail!("Invalid IHDR height exceeds max dimension");
    }

    let valid_color_types = [0, 2, 3, 4, 6];
    if !valid_color_types.contains(&ihdr_chunk.color_type) {
        bail!("Invalid IHDR color type: {}", ihdr_chunk.color_type);
    }

    let valid_bit_depths = match ihdr_chunk.color_type {
        0 => vec![1, 2, 4, 8, 16],
        2 => vec![8, 16],
        3 => vec![1, 2, 4, 8],
        4 => vec![8, 16],
        6 => vec![8, 16],
        _ => unreachable!(),
    };

    if !valid_bit_depths.contains(&ihdr_chunk.bit_depth) {
        bail!("IHDR chunk contains invalid bit depth for the given color type");
    }

    if ihdr_chunk.compression_method != 0 {
        bail!("Invalid IHDR chunk expected compression method to be 0");
    }

    if ihdr_chunk.filter_method != 0 {
        bail!("Invalid IHDR chunk expected filter method to be 0");
    }

    if ihdr_chunk.interlace_method != 0 && ihdr_chunk.interlace_method != 1 {
        bail!("Invalid IHDR chunk expected interlace method to be 0 or 1");
    }

    Ok(())
}
