use crate::ihdr::IHDRChunk;
use anyhow::{Result, anyhow, bail};

fn calculate_expected_decompressed_size(ihdr_chunk: &IHDRChunk) -> Result<u64> {
    let samples_per_pixel = match ihdr_chunk.color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => unreachable!(),
    };

    let bits_per_pixel = samples_per_pixel * ihdr_chunk.bit_depth;

    match ihdr_chunk.interlace_method {
        0 => {
            let packed_scanline_bytes =
                ((ihdr_chunk.width as u64) * (bits_per_pixel as u64) + 7) / 8;
            let scanline_bytes_with_filter = packed_scanline_bytes + 1;
            let decompressed_size = (ihdr_chunk.height as u64)
                .checked_mul(scanline_bytes_with_filter)
                .ok_or_else(|| anyhow!("Image decompressed size exceeds u64 capacity"))?;

            return Ok(decompressed_size);
        }
        1 => {
            let width = ihdr_chunk.width as u64;
            let height = ihdr_chunk.height as u64;
            let mut total_decompressed_size: u64 = 0;

            for i in 1..8 {
                let x_start = match i {
                    1 => 0,
                    2 => 4,
                    3 => 0,
                    4 => 2,
                    5 => 0,
                    6 => 1,
                    7 => 0,
                    _ => unreachable!(),
                };

                let y_start = match i {
                    1 => 0,
                    2 => 0,
                    3 => 4,
                    4 => 0,
                    5 => 2,
                    6 => 0,
                    7 => 1,
                    _ => unreachable!(),
                };

                let x_step = match i {
                    1 => 8,
                    2 => 8,
                    3 => 4,
                    4 => 4,
                    5 => 2,
                    6 => 2,
                    7 => 1,
                    _ => unreachable!(),
                };

                let y_step = match i {
                    1 => 8,
                    2 => 8,
                    3 => 8,
                    4 => 4,
                    5 => 4,
                    6 => 2,
                    7 => 2,
                    _ => unreachable!(),
                };

                if width <= x_start || height <= y_start {
                    continue;
                }

                let pass_width = (width - x_start + x_step - 1) / x_step;
                let pass_height = (height - y_start + y_step - 1) / y_step;

                let packed_scanline_bytes = (pass_width * (bits_per_pixel as u64) + 7) / 8;
                let scanline_bytes_with_filter = packed_scanline_bytes + 1;
                let decompressed_size = pass_height
                    .checked_mul(scanline_bytes_with_filter)
                    .ok_or_else(|| anyhow!("Image decompressed size exceeds u64 capacity"))?;

                total_decompressed_size = total_decompressed_size
                    .checked_add(decompressed_size)
                    .ok_or_else(|| anyhow!("Image decompressed size exceeds u64 capacity"))?;
            }

            return Ok(total_decompressed_size);
        }
        _ => unreachable!(),
    }
}

pub fn decompress_idat(ihdr_chunk: &IHDRChunk, compressed_image_data: &[u8]) -> Result<Vec<u8>> {
    let expected_decompressed_size =
        usize::try_from(calculate_expected_decompressed_size(ihdr_chunk)?)?;
    let decompressed_image_data =
        fdeflate::decompress_to_vec_bounded(compressed_image_data, expected_decompressed_size)
            .map_err(|err| match err {
                fdeflate::BoundedDecompressionError::DecompressionError { inner } => {
                    anyhow!("Failed to decompress IDAT stream: {inner:?}")
                }

                fdeflate::BoundedDecompressionError::OutputTooLarge { .. } => {
                    anyhow!("Decompressed image data exceeds expected size")
                }
            })?;

    if decompressed_image_data.len() != expected_decompressed_size {
        bail!("Invalid image decompressed image data is less than expected size");
    }

    Ok(decompressed_image_data)
}
