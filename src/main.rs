use anyhow::{Result, anyhow};
use png_decoder::decoder;
use std::{env, path::Path};

fn main() -> Result<()> {
    let file_path = env::args_os()
        .nth(1)
        .ok_or_else(|| anyhow!("Expected file path"))?;

    decoder::decoder(Path::new(&file_path))?;

    Ok(())
}
