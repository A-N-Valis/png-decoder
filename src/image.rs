use crate::ihdr::IHDRChunk;
use anyhow::{Result, bail};

pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u16; 4]>,
}

pub fn decode_image(unfiltered_image_data: &[u8], ihdr_chunk: &IHDRChunk) -> Result<DecodedImage> {
    let pixels = match ihdr_chunk.color_type {
        2 => match ihdr_chunk.bit_depth {
            8 => decode_truecolor8(unfiltered_image_data, false),
            _ => bail!("Image bit depth not supported"),
        },
        6 => match ihdr_chunk.bit_depth {
            8 => decode_truecolor8(unfiltered_image_data, true),
            _ => bail!("Image depth not supported"),
        },
        _ => bail!("Image color type not supported"),
    };

    Ok(DecodedImage {
        width: ihdr_chunk.width,
        height: ihdr_chunk.height,
        pixels,
    })
}

fn decode_truecolor8(unfiltered_image_data: &[u8], has_alpha: bool) -> Vec<[u16; 4]> {
    let num_channels = if has_alpha { 4 } else { 3 };
    let mut rgba16_pixels = Vec::with_capacity(unfiltered_image_data.len() / num_channels);
    let chunks = unfiltered_image_data.chunks_exact(num_channels);

    for chunk in chunks {
        let alpha_value = if has_alpha {
            (chunk[3] as u16) * 257
        } else {
            u16::MAX
        };

        rgba16_pixels.push([
            (chunk[0] as u16) * 257,
            (chunk[1] as u16) * 257,
            (chunk[2] as u16) * 257,
            alpha_value,
        ]);
    }

    return rgba16_pixels;
}
