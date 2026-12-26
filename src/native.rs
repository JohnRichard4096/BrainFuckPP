//! Standalone programs: unmodified runner | .bff | length (u64 LE) | magic.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"BFPPNAT1";
const FOOTER: u64 = 16;

fn payload_len(file: &mut File) -> io::Result<Option<u64>> {
    let size = file.metadata()?.len();
    if size < FOOTER {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-(FOOTER as i64)))?;
    let mut bytes = [0; 16];
    file.read_exact(&mut bytes)?;
    if &bytes[8..] != MAGIC {
        return Ok(None);
    }
    let len = u64::from_le_bytes(bytes[..8].try_into().unwrap());
    if len >= size - FOOTER || len < crate::format::HEADER_SIZE as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid embedded .bff length",
        ));
    }
    file.seek(SeekFrom::Start(size - FOOTER - len))?;
    Ok(Some(len))
}

/// Return the embedded container, or None for a normal runner.
pub fn embedded() -> io::Result<Option<Vec<u8>>> {
    let mut file = File::open(std::env::current_exe()?)?;
    let Some(len) = payload_len(&mut file)? else {
        return Ok(None);
    };
    let mut blob = Vec::new();
    file.take(len).read_to_end(&mut blob)?;
    if blob.len() as u64 != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Some(blob))
}

/// Write a validated .bff after a trusted, unpackaged bfpp runner.
pub fn pack(runtime: &Path, blob: &[u8], output: &Path) -> io::Result<u64> {
    let mut runner = File::open(runtime)?;
    if runner.metadata()?.len() < FOOTER || payload_len(&mut runner)?.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected an unpackaged bfpp runtime",
        ));
    }
    runner.rewind()?;
    // Never truncate the source, runtime or an unrelated executable, even via a link.
    let mut out = File::create_new(output)?;
    let result = (|| {
        let size = io::copy(&mut runner, &mut out)?;
        out.write_all(blob)?;
        out.write_all(&(blob.len() as u64).to_le_bytes())?;
        out.write_all(MAGIC)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = out.metadata()?.permissions().mode();
            out.set_permissions(std::fs::Permissions::from_mode(
                mode | ((mode & 0o444) >> 2),
            ))?;
        }
        Ok(size + blob.len() as u64 + FOOTER)
    })();
    if result.is_err() {
        drop(out);
        let _ = std::fs::remove_file(output);
    }
    result
}
