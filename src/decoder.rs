use crate::{
    crc::{self, update_crc},
    decompression::decompress_idat,
    filter::{reconstruct_adam7_passes, reconstruct_scanlines},
    ihdr::{IHDRChunk, parse_ihdr},
    image::{DecodedImage, decode_adam7_image, decode_image},
};
use anyhow::{Result, anyhow, bail};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Debug)]
pub struct ChunkLayout {
    pub chunk_length: u32,
    pub chunk_type: [u8; 4],
    pub chunk_data_offset: Option<u64>,
}

#[derive(Debug)]
struct ChunkIndex {
    plte_index: Option<usize>,
    trns_index: Option<usize>,
    idat_index: usize,
    idat_count: usize,
}

#[derive(Debug)]
pub enum TRNSChunk {
    Greyscale(u16),
    RGB([u16; 3]),
    Indexed(Vec<u8>),
}

pub fn decoder(input_path: &Path) -> Result<DecodedImage> {
    let mut file = File::open(input_path)?;
    validate_signature(&mut file)?;

    let parsed_chunks = parse_chunks(&mut file)?;

    let ihdr_chunk = parse_ihdr(&parsed_chunks, &mut file)?;
    let chunk_index = validate_chunk_structure(&parsed_chunks, &ihdr_chunk)?;

    let plte_chunk = chunk_index
        .plte_index
        .map(|index| parse_plte(index, &parsed_chunks, &ihdr_chunk, &mut file))
        .transpose()?;
    let plte_entry_count = plte_chunk.as_ref().map(|plte| plte.len());

    let trns_chunk = chunk_index
        .trns_index
        .map(|index| {
            parse_trns(
                index,
                &parsed_chunks,
                &ihdr_chunk,
                &mut file,
                plte_entry_count,
            )
        })
        .transpose()?;

    let compressed_image_data = collect_idat(
        &parsed_chunks,
        chunk_index.idat_index,
        chunk_index.idat_count,
        &mut file,
    )?;

    let decompressed_image_data = decompress_idat(&ihdr_chunk, &compressed_image_data)?;

    let image = if ihdr_chunk.interlace_method == 0 {
        let unfiltered_image_data = reconstruct_scanlines(
            &decompressed_image_data,
            &ihdr_chunk,
            ihdr_chunk.width,
            ihdr_chunk.height,
        )?;

        decode_image(
            &unfiltered_image_data,
            &ihdr_chunk,
            plte_chunk.as_deref(),
            trns_chunk.as_ref(),
            ihdr_chunk.width,
            ihdr_chunk.height,
        )?
    } else {
        let unfiltered_passes = reconstruct_adam7_passes(&decompressed_image_data, &ihdr_chunk)?;

        decode_adam7_image(
            &unfiltered_passes,
            &ihdr_chunk,
            plte_chunk.as_deref(),
            trns_chunk.as_ref(),
        )?
    };

    Ok(image)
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

fn validate_chunk_structure(
    parsed_chunks: &[ChunkLayout],
    ihdr_chunk: &IHDRChunk,
) -> Result<ChunkIndex> {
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

    Ok(ChunkIndex {
        plte_index: plte_pos,
        trns_index: trns_pos,
        idat_index: idat_pos,
        idat_count,
    })
}

fn parse_plte(
    plte_index: usize,
    parsed_chunks: &[ChunkLayout],
    ihdr_chunk: &IHDRChunk,
    file: &mut File,
) -> Result<Vec<[u8; 3]>> {
    let chunk = &parsed_chunks[plte_index];
    let chunk_length = chunk.chunk_length;

    if chunk_length == 0 {
        bail!("Invalid image expected PLTE chunk length to greater than zero");
    }

    if chunk_length % 3 != 0 {
        bail!("Invalid image expected PLTE chunk length to be divisible by 3");
    }

    let bit_depth = ihdr_chunk.bit_depth;

    let num_chunk_entries = (chunk_length / 3) as usize;
    let max_chunk_entries = 1 << bit_depth;

    if ihdr_chunk.color_type == 3 && num_chunk_entries > max_chunk_entries {
        bail!("Invalid image PLTE chunk entries exceeds max chunk entries {max_chunk_entries}");
    }

    if num_chunk_entries > 256 {
        bail!("Invalid image PLTE chunk entries exceed 256");
    }

    let mut entries = Vec::with_capacity(num_chunk_entries);
    let Some(chunk_data_offset) = chunk.chunk_data_offset else {
        bail!("PLTE chunk is missing its data offset");
    };
    file.seek(SeekFrom::Start(chunk_data_offset))?;

    for _ in 0..num_chunk_entries {
        let mut buffer = [0; 3];
        file.read_exact(&mut buffer)?;

        entries.push(buffer);
    }

    Ok(entries)
}

fn parse_trns(
    trns_index: usize,
    parsed_chunks: &[ChunkLayout],
    ihdr_chunk: &IHDRChunk,
    file: &mut File,
    plte_entry_count: Option<usize>,
) -> Result<TRNSChunk> {
    let chunk = &parsed_chunks[trns_index];

    if ihdr_chunk.color_type == 3 && chunk.chunk_length == 0 {
        return Ok(TRNSChunk::Indexed(Vec::new()));
    }

    let Some(chunk_data_offset) = chunk.chunk_data_offset else {
        bail!("tRNS chunk is missing its data offset");
    };
    file.seek(SeekFrom::Start(chunk_data_offset))?;

    let mask = ((1u32 << ihdr_chunk.bit_depth) - 1) as u16;

    match ihdr_chunk.color_type {
        0 => {
            if chunk.chunk_length != 2 {
                bail!("Invalid image expected tRNS to be 2 bytes for color type 0");
            }

            let mut buffer = [0; 2];
            file.read_exact(&mut buffer)?;

            let gray_value = u16::from_be_bytes(buffer) & mask;
            Ok(TRNSChunk::Greyscale(gray_value))
        }
        2 => {
            if chunk.chunk_length != 6 {
                bail!("Invalid image expected tRNS to be 6 bytes for color type 2");
            }

            let mut buffer = [0; 6];
            file.read_exact(&mut buffer)?;

            let rgb_value = [
                u16::from_be_bytes(buffer[0..2].try_into()?) & mask,
                u16::from_be_bytes(buffer[2..4].try_into()?) & mask,
                u16::from_be_bytes(buffer[4..6].try_into()?) & mask,
            ];

            Ok(TRNSChunk::RGB(rgb_value))
        }
        3 => {
            let Some(plte_entry_count) = plte_entry_count else {
                bail!("Invalid image expected PLTE chunk in color type 3");
            };

            if chunk.chunk_length as usize > plte_entry_count {
                bail!(
                    "Invalid image found tRNS length to be greater than number of palette entries"
                );
            }

            let mut alpha_values = vec![0; chunk.chunk_length as usize];
            file.read_exact(&mut alpha_values)?;

            Ok(TRNSChunk::Indexed(alpha_values))
        }
        _ => unreachable!(),
    }
}

fn collect_idat(
    parsed_chunks: &[ChunkLayout],
    idat_index: usize,
    idat_count: usize,
    file: &mut File,
) -> Result<Vec<u8>> {
    let mut compressed_image_data = Vec::new();

    for i in idat_index..(idat_index + idat_count) {
        let idat_chunk = &parsed_chunks[i];

        let Some(idat_data_offset) = idat_chunk.chunk_data_offset else {
            continue;
        };

        file.seek(SeekFrom::Start(idat_data_offset))?;

        let mut buffer = vec![0; idat_chunk.chunk_length as usize];
        file.read_exact(&mut buffer)?;

        compressed_image_data.extend_from_slice(&buffer);
    }

    if compressed_image_data.len() == 0 {
        bail!("Invalid image expected total IDAT chunk size to be greater than 0");
    }

    Ok(compressed_image_data)
}
