use crate::{decoder::TRNSChunk, ihdr::IHDRChunk};
use anyhow::{Result, bail};

pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u16; 4]>,
}

pub fn decode_image(
    unfiltered_image_data: &[u8],
    ihdr_chunk: &IHDRChunk,
    plte: Option<&[[u8; 3]]>,
    trns_chunk: Option<&TRNSChunk>,
    width: u32,
    height: u32,
) -> Result<DecodedImage> {
    let pixels = match ihdr_chunk.color_type {
        0 => {
            let trns_sample = match trns_chunk {
                Some(TRNSChunk::Greyscale(value)) => Some(*value),
                _ => None,
            };
            match ihdr_chunk.bit_depth {
                1 | 2 | 4 => {
                    decode_packed_greyscale(unfiltered_image_data, ihdr_chunk, trns_sample, width)?
                }
                8 => decode_greyscale8(unfiltered_image_data, false, trns_sample),
                16 => decode_greyscale16(unfiltered_image_data, false, trns_sample)?,
                _ => unreachable!(),
            }
        }
        2 => {
            let trns_sample = match trns_chunk {
                Some(TRNSChunk::RGB(value)) => Some(*value),
                _ => None,
            };

            match ihdr_chunk.bit_depth {
                8 => decode_truecolor8(unfiltered_image_data, false, trns_sample),
                16 => decode_truecolor16(unfiltered_image_data, false, trns_sample)?,
                _ => unreachable!(),
            }
        }
        3 => {
            let Some(plte) = plte else { unreachable!() };
            let alpha_values = match trns_chunk {
                Some(TRNSChunk::Indexed(values)) => Some(values.as_slice()),
                _ => None,
            };

            match ihdr_chunk.bit_depth {
                1 | 2 | 4 | 8 => {
                    decode_indexed(unfiltered_image_data, ihdr_chunk, plte, alpha_values, width)?
                }
                _ => unreachable!(),
            }
        }
        4 => match ihdr_chunk.bit_depth {
            8 => decode_greyscale8(unfiltered_image_data, true, None),
            16 => decode_greyscale16(unfiltered_image_data, true, None)?,
            _ => unreachable!(),
        },
        6 => match ihdr_chunk.bit_depth {
            8 => decode_truecolor8(unfiltered_image_data, true, None),
            16 => decode_truecolor16(unfiltered_image_data, true, None)?,
            _ => unreachable!(),
        },
        _ => bail!("Image color type not supported"),
    };

    Ok(DecodedImage {
        width,
        height,
        pixels,
    })
}

pub fn decode_adam7_image(
    unfiltered_passes: &[Vec<u8>; 7],
    ihdr_chunk: &IHDRChunk,
    plte: Option<&[[u8; 3]]>,
    trns_chunk: Option<&TRNSChunk>,
) -> Result<DecodedImage> {
    let width = ihdr_chunk.width as u64;
    let height = ihdr_chunk.height as u64;

    let x_start_arr = [0, 4, 0, 2, 0, 1, 0];
    let y_start_arr = [0, 0, 4, 0, 2, 0, 1];

    let x_step_arr = [8, 8, 4, 4, 2, 2, 1];
    let y_step_arr = [8, 8, 8, 4, 4, 2, 2];

    let pixel_count = usize::try_from(width * height)?;
    let mut pixels = vec![[0u16; 4]; pixel_count];

    for i in 0..7 {
        let x_start = x_start_arr[i];
        let y_start = y_start_arr[i];

        let x_step = x_step_arr[i];
        let y_step = y_step_arr[i];

        if width <= x_start || height <= y_start {
            continue;
        }

        let pass_width = (width - x_start + x_step - 1) / x_step;
        let pass_height = (height - y_start + y_step - 1) / y_step;

        let pass_image = decode_image(
            &unfiltered_passes[i],
            ihdr_chunk,
            plte,
            trns_chunk,
            pass_width as u32,
            pass_height as u32,
        )?;

        for (index, pixel) in pass_image.pixels.iter().enumerate() {
            let index = index as u64;

            let c = index % pass_width;
            let r = index / pass_width;

            let x = x_start + c * x_step;
            let y = y_start + r * y_step;

            let dest_index = usize::try_from(y * width + x)?;
            pixels[dest_index] = *pixel;
        }
    }

    Ok(DecodedImage {
        width: ihdr_chunk.width,
        height: ihdr_chunk.height,
        pixels,
    })
}

fn decode_truecolor8(
    unfiltered_image_data: &[u8],
    has_alpha: bool,
    trns_sample: Option<[u16; 3]>,
) -> Vec<[u16; 4]> {
    let num_channels = if has_alpha { 4 } else { 3 };
    let mut rgba16_pixels = Vec::with_capacity(unfiltered_image_data.len() / num_channels);
    let chunks = unfiltered_image_data.chunks_exact(num_channels);

    for chunk in chunks {
        let r = chunk[0] as u16;
        let g = chunk[1] as u16;
        let b = chunk[2] as u16;

        let alpha_value = if has_alpha {
            (chunk[3] as u16) * 257
        } else if trns_sample == Some([r, g, b]) {
            0
        } else {
            u16::MAX
        };

        rgba16_pixels.push([r * 257, g * 257, b * 257, alpha_value]);
    }

    return rgba16_pixels;
}

fn decode_truecolor16(
    unfiltered_image_data: &[u8],
    has_alpha: bool,
    trns_sample: Option<[u16; 3]>,
) -> Result<Vec<[u16; 4]>> {
    let num_channels = if has_alpha { 4 } else { 3 };
    let mut rgba16_pixels = Vec::with_capacity(unfiltered_image_data.len() / (num_channels * 2));
    let chunks = unfiltered_image_data.chunks_exact(num_channels * 2);

    for chunk in chunks {
        let r = u16::from_be_bytes(chunk[0..2].try_into()?);
        let g = u16::from_be_bytes(chunk[2..4].try_into()?);
        let b = u16::from_be_bytes(chunk[4..6].try_into()?);

        let alpha_value = if has_alpha {
            u16::from_be_bytes(chunk[6..8].try_into()?)
        } else if trns_sample == Some([r, g, b]) {
            0
        } else {
            u16::MAX
        };

        rgba16_pixels.push([r, g, b, alpha_value]);
    }

    return Ok(rgba16_pixels);
}

fn decode_greyscale8(
    unfiltered_image_data: &[u8],
    has_alpha: bool,
    trns_sample: Option<u16>,
) -> Vec<[u16; 4]> {
    let num_channels = if has_alpha { 2 } else { 1 };
    let mut rgba16_pixels = Vec::with_capacity(unfiltered_image_data.len() / num_channels);
    let chunks = unfiltered_image_data.chunks_exact(num_channels);

    for chunk in chunks {
        let alpha_value = if has_alpha {
            (chunk[1] as u16) * 257
        } else if trns_sample == Some(chunk[0] as u16) {
            0
        } else {
            u16::MAX
        };

        let greyscale_value = (chunk[0] as u16) * 257;

        rgba16_pixels.push([
            greyscale_value,
            greyscale_value,
            greyscale_value,
            alpha_value,
        ]);
    }

    return rgba16_pixels;
}

fn decode_greyscale16(
    unfiltered_image_data: &[u8],
    has_alpha: bool,
    trns_sample: Option<u16>,
) -> Result<Vec<[u16; 4]>> {
    let num_channels = if has_alpha { 2 } else { 1 };
    let mut rgba16_pixels = Vec::with_capacity(unfiltered_image_data.len() / (num_channels * 2));
    let chunks = unfiltered_image_data.chunks_exact(num_channels * 2);

    for chunk in chunks {
        let greyscale_value = u16::from_be_bytes(chunk[0..2].try_into()?);
        let alpha_value = if has_alpha {
            u16::from_be_bytes(chunk[2..4].try_into()?)
        } else if trns_sample == Some(greyscale_value) {
            0
        } else {
            u16::MAX
        };

        rgba16_pixels.push([
            greyscale_value,
            greyscale_value,
            greyscale_value,
            alpha_value,
        ]);
    }

    return Ok(rgba16_pixels);
}

fn extract_packed_samples(
    unfiltered_image_data: &[u8],
    ihdr_chunk: &IHDRChunk,
    width: u32,
) -> Result<Vec<u8>> {
    let mut unpacked_samples = Vec::new();

    let bit_depth = ihdr_chunk.bit_depth;
    let bitmask = u8::MAX >> (8 - bit_depth);

    let scanline_data_size = ihdr_chunk.scanline_data_size(width as u64);

    for scanline in unfiltered_image_data.chunks_exact(usize::try_from(scanline_data_size)?) {
        let mut samples_extracted = 0;
        'row: for &data in scanline {
            for i in 0..(8 / bit_depth) {
                if samples_extracted == width {
                    break 'row;
                }

                let shift = 8 - (i + 1) * bit_depth;
                unpacked_samples.push((data >> shift) & bitmask);

                samples_extracted += 1;
            }
        }
    }

    return Ok(unpacked_samples);
}

fn decode_packed_greyscale(
    unfiltered_image_data: &[u8],
    ihdr_chunk: &IHDRChunk,
    trns_sample: Option<u16>,
    width: u32,
) -> Result<Vec<[u16; 4]>> {
    let unpacked_samples = extract_packed_samples(unfiltered_image_data, ihdr_chunk, width)?;
    let scale_factor = 65535 / ((1 << ihdr_chunk.bit_depth) - 1);
    let mut rgba16_pixels = Vec::with_capacity(unpacked_samples.len());

    for data in unpacked_samples {
        let alpha_value = if trns_sample == Some(data as u16) {
            0
        } else {
            u16::MAX
        };
        let greyscale_value = (data as u16) * scale_factor;

        rgba16_pixels.push([
            greyscale_value,
            greyscale_value,
            greyscale_value,
            alpha_value,
        ]);
    }

    Ok(rgba16_pixels)
}

fn decode_indexed(
    unfiltered_image_data: &[u8],
    ihdr_chunk: &IHDRChunk,
    plte: &[[u8; 3]],
    alpha_values: Option<&[u8]>,
    width: u32,
) -> Result<Vec<[u16; 4]>> {
    let indices = extract_packed_samples(unfiltered_image_data, ihdr_chunk, width)?;
    let mut rgba16_pixels = Vec::with_capacity(indices.len());

    for index in indices {
        match plte.get(index as usize) {
            Some(&[r, g, b]) => {
                let alpha_value = alpha_values
                    .and_then(|values| values.get(index as usize))
                    .copied()
                    .unwrap_or(255) as u16
                    * 257;

                rgba16_pixels.push([
                    (r as u16) * 257,
                    (g as u16) * 257,
                    (b as u16) * 257,
                    alpha_value,
                ]);
            }

            None => {
                rgba16_pixels.push([0, 0, 0, u16::MAX]);
            }
        }
    }

    Ok(rgba16_pixels)
}
