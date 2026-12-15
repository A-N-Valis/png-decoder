use anyhow::{Result, anyhow};
use png_decoder::{decoder, pam::export_pam};
use std::{env, path::Path};

fn main() -> Result<()> {
    let input_path = env::args_os()
        .nth(1)
        .ok_or_else(|| anyhow!("Expected input PNG file path"))?;

    let output_path = env::args_os()
        .nth(2)
        .ok_or_else(|| anyhow!("Expected output PAM path"))?;

    let image = decoder::decoder(Path::new(&input_path))?;
    export_pam(&image, Path::new(&output_path))?;

    Ok(())
}
