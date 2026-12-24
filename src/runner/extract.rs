//! Unpacks a runner archive, refusing entries that leave the target folder.

use std::{fs::File, path::Path};

use anyhow::{Context, Result, bail};

pub fn extract(archive: &Path, destination: &Path) -> Result<()> {
    std::fs::create_dir_all(destination)?;
    let file = File::open(archive).with_context(|| format!("cannot open {}", archive.display()))?;
    if archive.extension().is_some_and(|e| e == "zip") {
        unzip(file, destination)
    } else {
        untar(file, destination)
    }
}

fn untar(file: File, destination: &Path) -> Result<()> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if !entry.unpack_in(destination)? {
            bail!("unsafe path in archive: {}", entry.path()?.display());
        }
    }
    Ok(())
}

fn unzip(file: File, destination: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(file)?;
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        if entry.enclosed_name().is_none() {
            bail!("unsafe path in archive at entry {index}");
        }
    }
    archive.extract(destination)?;
    Ok(())
}
