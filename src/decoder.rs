use anyhow::{Result, anyhow, bail};
use std::{fs::File, io::Read, path::Path};

use crate::{
    crc::{self, update_crc},
    ihdr::parse_ihdr,
};

#[derive(Debug)]
pub struct ChunkLayout {
    pub chunk_length: u32,
    pub chunk_type: [u8; 4],
    pub chunk_data_offset: Option<u64>,
}

pub fn decoder(file_path: &Path) -> Result<()> {
    let mut file = File::open(file_path)?;
    validate_signature(&mut file)?;

    let parsed_chunks = parse_chunks(&mut file)?;

    let ihdr_chunk = parse_ihdr(&parsed_chunks, &mut file)?;
    println!("{ihdr_chunk:#?}");

    Ok(())
}

fn validate_signature(file: &mut File) -> Result<()> {
    let mut sig_buffer = [0; 8];
    file.read_exact(&mut sig_buffer)?;

    if sig_buffer != [137, 80, 78, 71, 13, 10, 26, 10] {
        bail!("File has invalid signature");
    }

    Ok(())
}

fn parse_chunks(file: &mut File) -> Result<Vec<ChunkLayout>> {
    let file_size = file.metadata()?.len();
    let mut pos = 8;

    let mut parsed_chunks = Vec::new();
    let crc_table = crc::make_crc_table();

    let mut read_buffer = [0; 8192];
    while pos < file_size {
        let mut chunk_header = [0; 8];
        file.read_exact(&mut chunk_header)?;

        let chunk_length = u32::from_be_bytes(chunk_header[0..4].try_into()?);
        if chunk_length > (1 << 31) - 1 {
            bail!("Invalid chunk length")
        }

        let chunk_type: [u8; 4] = chunk_header[4..8].try_into()?;
        pos += 8;

        let chunk_end_offset = pos
            .checked_add(chunk_length as u64 + 4)
            .ok_or_else(|| anyhow!("Chunk data end offset caused overflow"))?;

        if chunk_end_offset > file_size {
            bail!("Chunk extends beyond end of file");
        }

        let chunk_data_offset = if chunk_length > 0 { Some(pos) } else { None };

        let mut calculated_crc = update_crc(0xffffffff, &crc_table, &chunk_type);

        let mut available_chunk_length = chunk_length;

        while available_chunk_length > 0 {
            let read_size = available_chunk_length.min(8192);
            file.read_exact(&mut read_buffer[..read_size as usize])?;

            calculated_crc = update_crc(
                calculated_crc,
                &crc_table,
                &read_buffer[..read_size as usize],
            );
            available_chunk_length -= read_size;
        }

        let mut chunk_crc_bytes = [0; 4];
        file.read_exact(&mut chunk_crc_bytes)?;

        calculated_crc = calculated_crc ^ 0xffffffff;

        if calculated_crc != u32::from_be_bytes(chunk_crc_bytes) {
            bail!("Image is corrupted found invalid CRC");
        }

        parsed_chunks.push(ChunkLayout {
            chunk_length,
            chunk_type,
            chunk_data_offset,
        });

        pos = chunk_end_offset;
    }

    if parsed_chunks.len() < 3 {
        bail!("Invalid image has fewer than 3 chunks");
    }

    Ok(parsed_chunks)
}
