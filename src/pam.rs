use crate::image::DecodedImage;
use anyhow::Result;
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

pub fn export_pam(image: &DecodedImage, output_path: &Path) -> Result<()> {
    let file = File::create(output_path)?;
    let header = format!(
        "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 65535\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
        image.width, image.height
    );

    let mut buf_writer = BufWriter::new(file);
    buf_writer.write_all(header.as_bytes())?;

    for pixel in &image.pixels {
        for sample in pixel {
            buf_writer.write_all(&sample.to_be_bytes())?;
        }
    }

    buf_writer.flush()?;

    Ok(())
}
