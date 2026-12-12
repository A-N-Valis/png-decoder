use anyhow::{Result, anyhow, bail};
use std::{fs::File, io::Read, path::Path};

use crate::{
    crc::{self, update_crc},
    ihdr::{IHDRChunk, parse_ihdr},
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
    validate_chunk_structure(&parsed_chunks, &ihdr_chunk)?;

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

fn validate_chunk_structure(parsed_chunks: &[ChunkLayout], ihdr_chunk: &IHDRChunk) -> Result<()> {
    let parsed_chunks_len = parsed_chunks.len();

    if parsed_chunks[parsed_chunks_len - 1].chunk_type != [b'I', b'E', b'N', b'D'] {
        bail!("Invalid image expected last chunk to be IEND");
    }

    if parsed_chunks[parsed_chunks_len - 1].chunk_length != 0 {
        bail!("Invalid image expected last chunk to have length 0");
    }

    let mut plte_count = 0;
    let mut idat_count = 0;
    let mut trns_count = 0;

    let mut plte_pos = None;
    let mut idat_pos = None;
    let mut trns_pos = None;

    for i in 1..parsed_chunks_len - 1 {
        let chunk_type = parsed_chunks[i].chunk_type;

        let is_invalid_chunk_type = chunk_type.iter().any(|&x| !x.is_ascii_alphabetic());

        if is_invalid_chunk_type {
            bail!(
                "Invalid image expected all four bytes in chunk type {chunk_type:?} to be alphabetic"
            );
        }

        if chunk_type[0].is_ascii_uppercase()
            && chunk_type != [b'I', b'E', b'N', b'D']
            && chunk_type != [b'P', b'L', b'T', b'E']
            && chunk_type != [b'I', b'D', b'A', b'T']
        {
            bail!("Invalid image found presence of unknown critical chunk");
        }

        if chunk_type == [b'I', b'E', b'N', b'D'] {
            bail!("Invalid image found presence of multiple IEND chunks");
        } else if chunk_type == [b'P', b'L', b'T', b'E'] {
            plte_count += 1;

            if plte_pos.is_none() {
                plte_pos = Some(i);
            }
        } else if chunk_type == [b'I', b'D', b'A', b'T'] {
            idat_count += 1;

            if idat_pos.is_none() {
                idat_pos = Some(i);
            }
        } else if chunk_type == [b't', b'R', b'N', b'S'] {
            trns_count += 1;

            if trns_pos.is_none() {
                trns_pos = Some(i);
            }
        }

        if plte_count > 1 {
            bail!("Invalid image found presence of multiple PLTE chunks");
        }

        if trns_count > 1 {
            bail!("Invalid image found presence of multiple tRNS chunks")
        }
    }

    let Some(idat_pos) = idat_pos else {
        bail!("Invalid image did not find presence of any IDAT chunks");
    };

    for i in idat_pos..(idat_pos + idat_count) {
        if parsed_chunks[i].chunk_type != [b'I', b'D', b'A', b'T'] {
            bail!("Invalid image IDAT chunks must be consecutive");
        }
    }

    if let Some(plte_pos) = plte_pos {
        if plte_pos > idat_pos {
            bail!("Invalid image expected PLTE chunk to be before IDAT chunk");
        }

        if let Some(trns_pos) = trns_pos {
            if trns_pos < plte_pos {
                bail!("Invalid image tRNS was expected to be after PLTE");
            }
        }
    }

    if let Some(trns_pos) = trns_pos {
        if trns_pos > idat_pos {
            bail!("Invalid image tRNS was expected to be before IDAT");
        }
    }

    let color_type = ihdr_chunk.color_type;

    if (color_type == 0 || color_type == 4) && plte_count > 0 {
        bail!("Invalid image found PLTE chunk with color type: {color_type}");
    }

    if color_type == 3 && plte_count == 0 {
        bail!("Invalid image expected PLTE chunk with color type 3");
    }

    if trns_count > 0 && (color_type == 4 || color_type == 6) {
        bail!("Invalid image found tRNS chunk with color type: {color_type}");
    }

    Ok(())
}
