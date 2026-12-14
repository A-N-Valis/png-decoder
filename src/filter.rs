use crate::ihdr::IHDRChunk;
use anyhow::{Result, anyhow, bail};

pub fn reconstruct_scanlines(
    decompressed_image_data: &[u8],
    ihdr_chunk: &IHDRChunk,
) -> Result<Vec<u8>> {
    let scanline_data_size = ihdr_chunk.scanline_data_size(ihdr_chunk.width as u64);
    let filtered_scanline_size = usize::try_from(scanline_data_size + 1)?;
    let unfiltered_image_size = (ihdr_chunk.height as u64)
        .checked_mul(scanline_data_size)
        .ok_or_else(|| anyhow!("Image unfiltered size exceeds u64 capacity"))?;

    let scanline_data_size = usize::try_from(scanline_data_size)?;
    let mut unfiltered_image_data = Vec::with_capacity(usize::try_from(unfiltered_image_size)?);
    let chunks = decompressed_image_data.chunks_exact(filtered_scanline_size);

    for chunk in chunks {
        let (filter_type, chunk_data) = chunk
            .split_first()
            .ok_or_else(|| anyhow!("Missing scanline filter bytes"))?;

        let curr_offset = unfiltered_image_data.len();
        unfiltered_image_data.extend_from_slice(chunk_data);

        let (prev_scanlines, curr_scanline) = unfiltered_image_data.split_at_mut(curr_offset);

        let prev_scanline = if prev_scanlines.is_empty() {
            None
        } else {
            Some(&prev_scanlines[prev_scanlines.len() - scanline_data_size..])
        };

        reconstruct_scanline(ihdr_chunk, *filter_type, curr_scanline, prev_scanline)?;
    }

    Ok(unfiltered_image_data)
}

fn reconstruct_scanline(
    ihdr_chunk: &IHDRChunk,
    filter_type: u8,
    curr_scanline: &mut [u8],
    prev_scanline: Option<&[u8]>,
) -> Result<()> {
    let bits_per_pixel = ihdr_chunk.bits_per_pixel();
    let filter_bpp = ((bits_per_pixel + 7) / 8) as usize;

    for i in 0..curr_scanline.len() {
        let left_value = if i >= filter_bpp {
            curr_scanline[i - filter_bpp]
        } else {
            0
        };

        let up_value = prev_scanline.map_or(0, |ps| ps[i]);

        let up_left_value = if i >= filter_bpp {
            prev_scanline.map_or(0, |ps| ps[i - filter_bpp])
        } else {
            0
        };

        match filter_type {
            0 => {}
            1 => curr_scanline[i] = curr_scanline[i].wrapping_add(left_value),
            2 => curr_scanline[i] = curr_scanline[i].wrapping_add(up_value),
            3 => {
                curr_scanline[i] =
                    curr_scanline[i].wrapping_add(((left_value as u16 + up_value as u16) / 2) as u8)
            }
            4 => {
                curr_scanline[i] = curr_scanline[i].wrapping_add(paeth_predictor(
                    left_value,
                    up_value,
                    up_left_value,
                ));
            }
            _ => bail!("Invalid image expected filter type to be between 0 and 4"),
        }
    }

    Ok(())
}

fn paeth_predictor(left_value: u8, up_value: u8, up_left_value: u8) -> u8 {
    let p = left_value as i32 + up_value as i32 - up_left_value as i32;
    let pa = p.abs_diff(left_value as i32);
    let pb = p.abs_diff(up_value as i32);
    let pc = p.abs_diff(up_left_value as i32);

    if pa <= pb && pa <= pc {
        return left_value;
    } else if pb <= pc {
        return up_value;
    } else {
        return up_left_value;
    }
}
