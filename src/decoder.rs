use anyhow::{Result, bail};
use std::{fs::File, io::Read, path::Path};

pub fn decoder(file_path: &Path) -> Result<()> {
    let mut file = File::open(file_path)?;
    validate_signature(&mut file)?;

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
