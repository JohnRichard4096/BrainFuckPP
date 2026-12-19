//! The `.bff` container format used by bf++.
//!
//! A `.bff` file is a fixed 36-byte header followed by the bytecode. All
//! integers are little-endian.
//!
//! ```text
//! offset  size  field
//! 0       4     magic, b"BFC\x00"
//! 4       2     format version
//! 6       16    compiler name, NUL padded
//! 22      2     compiler major
//! 24      2     compiler minor
//! 26      2     compiler patch
//! 28      4     bytecode length
//! 32      4     bytecode CRC-32
//! 36      ..    bytecode
//! ```
//!
//! Loading checks the magic, the format version, the compiler name, the
//! compiler major version, the declared length and the checksum. A file that
//! fails any of those is rejected before a single instruction runs.

use std::fmt;

/// Magic bytes at the start of every `.bff` file.
pub const MAGIC: [u8; 4] = *b"BFC\x00";

/// Container format version written by this build.
///
/// Bumped whenever the instruction set grows, so an older runner rejects a
/// newer file outright instead of decoding opcodes it does not know.
pub const FORMAT_VERSION: u16 = 2;

/// Name recorded in the header.
pub const COMPILER_NAME: &str = "bf++";

/// Width of the NUL-padded compiler name field.
pub const NAME_FIELD: usize = 16;

/// Total header size in bytes.
pub const HEADER_SIZE: usize = 36;

/// Version of this build, parsed from `CARGO_PKG_VERSION`.
pub fn compiler_version() -> (u16, u16, u16) {
    parse_version(env!("CARGO_PKG_VERSION"))
}

fn parse_version(text: &str) -> (u16, u16, u16) {
    let mut parts = text.split('.').map(|p| p.parse::<u16>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// The decoded header of a `.bff` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub format_version: u16,
    pub compiler_name: String,
    pub compiler_version: (u16, u16, u16),
    pub code_len: u32,
    pub code_crc: u32,
}

/// Why a `.bff` file was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// Fewer bytes than a header.
    TooShort(usize),
    /// The first four bytes are not [`MAGIC`].
    BadMagic([u8; 4]),
    /// The file was written by a newer container format.
    UnsupportedFormat { found: u16, supported: u16 },
    /// The header names a different compiler.
    ForeignCompiler(String),
    /// The compiler major version differs, so the bytecode may not be readable.
    IncompatibleCompiler {
        found: (u16, u16, u16),
        expected: (u16, u16, u16),
    },
    /// The declared bytecode length disagrees with the file size.
    LengthMismatch { declared: u32, actual: usize },
    /// The bytecode does not match the recorded checksum.
    ChecksumMismatch { declared: u32, computed: u32 },
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::TooShort(len) => write!(
                f,
                "file is {len} bytes, shorter than the {HEADER_SIZE}-byte header"
            ),
            FormatError::BadMagic(magic) => {
                write!(f, "bad magic {magic:02x?}, expected BFC\\0")
            }
            FormatError::UnsupportedFormat { found, supported } => write!(
                f,
                "container format {found} is newer than the supported format {supported}"
            ),
            FormatError::ForeignCompiler(name) => {
                write!(f, "compiled by {name:?}, expected {COMPILER_NAME:?}")
            }
            FormatError::IncompatibleCompiler { found, expected } => write!(
                f,
                "compiler {}.{}.{} is incompatible with {}.{}.{}",
                found.0, found.1, found.2, expected.0, expected.1, expected.2
            ),
            FormatError::LengthMismatch { declared, actual } => write!(
                f,
                "header declares {declared} bytes of bytecode, file holds {actual}"
            ),
            FormatError::ChecksumMismatch { declared, computed } => write!(
                f,
                "checksum mismatch: header {declared:08x}, computed {computed:08x}"
            ),
        }
    }
}

impl std::error::Error for FormatError {}

/// CRC-32 (IEEE 802.3), bitwise so there is no table to keep around.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Wrap bytecode in a `.bff` container.
pub fn encode(code: &[u8]) -> Vec<u8> {
    encode_with_version(code, FORMAT_VERSION)
}

/// Wrap bytecode in a `.bff` container, claiming a specific format version.
///
/// Only lower the version when the bytecode really is a subset of that
/// version's instruction set — `bfppc --compat` does exactly that, since a
/// Brainfuck-dialect program uses nothing beyond `0x00`–`0x06`.
pub fn encode_with_version(code: &[u8], version: u16) -> Vec<u8> {
    let (major, minor, patch) = compiler_version();

    let mut name = [0u8; NAME_FIELD];
    let raw = COMPILER_NAME.as_bytes();
    let n = raw.len().min(NAME_FIELD);
    name[..n].copy_from_slice(&raw[..n]);

    let mut out = Vec::with_capacity(HEADER_SIZE + code.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&name);
    out.extend_from_slice(&major.to_le_bytes());
    out.extend_from_slice(&minor.to_le_bytes());
    out.extend_from_slice(&patch.to_le_bytes());
    out.extend_from_slice(&(code.len() as u32).to_le_bytes());
    out.extend_from_slice(&crc32(code).to_le_bytes());
    out.extend_from_slice(code);
    out
}

/// Parse and validate a `.bff` file, returning its header and bytecode.
pub fn decode(bytes: &[u8]) -> Result<(Header, Vec<u8>), FormatError> {
    if bytes.len() < HEADER_SIZE {
        return Err(FormatError::TooShort(bytes.len()));
    }

    let magic: [u8; 4] = bytes[0..4].try_into().expect("length checked");
    if magic != MAGIC {
        return Err(FormatError::BadMagic(magic));
    }

    let format_version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if format_version > FORMAT_VERSION {
        return Err(FormatError::UnsupportedFormat {
            found: format_version,
            supported: FORMAT_VERSION,
        });
    }

    let name_raw = &bytes[6..6 + NAME_FIELD];
    let name_end = name_raw.iter().position(|&b| b == 0).unwrap_or(NAME_FIELD);
    let compiler_name = String::from_utf8_lossy(&name_raw[..name_end]).into_owned();
    if compiler_name != COMPILER_NAME {
        return Err(FormatError::ForeignCompiler(compiler_name));
    }

    let major = u16::from_le_bytes([bytes[22], bytes[23]]);
    let minor = u16::from_le_bytes([bytes[24], bytes[25]]);
    let patch = u16::from_le_bytes([bytes[26], bytes[27]]);
    let code_len = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
    let code_crc = u32::from_le_bytes([bytes[32], bytes[33], bytes[34], bytes[35]]);

    let expected = compiler_version();
    if major != expected.0 {
        return Err(FormatError::IncompatibleCompiler {
            found: (major, minor, patch),
            expected,
        });
    }

    let body = &bytes[HEADER_SIZE..];
    if body.len() != code_len as usize {
        return Err(FormatError::LengthMismatch {
            declared: code_len,
            actual: body.len(),
        });
    }

    let computed = crc32(body);
    if computed != code_crc {
        return Err(FormatError::ChecksumMismatch {
            declared: code_crc,
            computed,
        });
    }

    Ok((
        Header {
            format_version,
            compiler_name,
            compiler_version: (major, minor, patch),
            code_len,
            code_crc,
        },
        body.to_vec(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        crate::compile("+[>+<-].").unwrap()
    }

    #[test]
    fn round_trips() {
        let code = sample();
        let blob = encode(&code);
        assert_eq!(blob.len(), HEADER_SIZE + code.len());
        assert_eq!(&blob[0..4], &MAGIC);

        let (header, decoded) = decode(&blob).unwrap();
        assert_eq!(decoded, code);
        assert_eq!(header.format_version, FORMAT_VERSION);
        assert_eq!(header.compiler_name, COMPILER_NAME);
        assert_eq!(header.compiler_version, compiler_version());
        assert_eq!(header.code_len, code.len() as u32);
        assert_eq!(header.code_crc, crc32(&code));
    }

    #[test]
    fn header_layout_is_stable() {
        let blob = encode(&[0x00]);
        assert_eq!(&blob[0..4], b"BFC\x00");
        assert_eq!(u16::from_le_bytes([blob[4], blob[5]]), FORMAT_VERSION);
        assert_eq!(&blob[6..10], b"bf++");
        assert_eq!(blob[10..22], [0u8; 12]);
        assert_eq!(
            u32::from_le_bytes([blob[28], blob[29], blob[30], blob[31]]),
            1
        );
        assert_eq!(blob[36], 0x00);
    }

    #[test]
    fn rejects_short_files() {
        assert!(matches!(decode(b"BFC"), Err(FormatError::TooShort(3))));
    }

    #[test]
    fn rejects_bad_magic() {
        let mut blob = encode(&sample());
        blob[0] = b'X';
        assert!(matches!(decode(&blob), Err(FormatError::BadMagic(_))));
    }

    #[test]
    fn rejects_newer_container_format() {
        let mut blob = encode(&sample());
        blob[4..6].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
        assert!(matches!(
            decode(&blob),
            Err(FormatError::UnsupportedFormat { .. })
        ));
    }

    #[test]
    fn accepts_older_container_formats() {
        // A file written before the instruction set grew still loads: the
        // format version is a floor, not an equality check.
        let mut blob = encode(&sample());
        blob[4..6].copy_from_slice(&(FORMAT_VERSION - 1).to_le_bytes());
        let (header, decoded) = decode(&blob).unwrap();
        assert_eq!(header.format_version, FORMAT_VERSION - 1);
        assert_eq!(decoded, sample());
    }

    #[test]
    fn rejects_foreign_compiler() {
        let mut blob = encode(&sample());
        blob[6..22].fill(0);
        blob[6..11].copy_from_slice(b"bfppc");
        assert!(matches!(
            decode(&blob),
            Err(FormatError::ForeignCompiler(name)) if name == "bfppc"
        ));
    }

    #[test]
    fn rejects_incompatible_major_version() {
        let mut blob = encode(&sample());
        let (major, _, _) = compiler_version();
        blob[22..24].copy_from_slice(&(major + 1).to_le_bytes());
        assert!(matches!(
            decode(&blob),
            Err(FormatError::IncompatibleCompiler { .. })
        ));
    }

    #[test]
    fn accepts_a_different_minor_version() {
        let mut blob = encode(&sample());
        let (_, minor, _) = compiler_version();
        blob[24..26].copy_from_slice(&(minor + 7).to_le_bytes());
        assert!(decode(&blob).is_ok());
    }

    #[test]
    fn rejects_length_mismatch() {
        let mut blob = encode(&sample());
        blob[28..32].copy_from_slice(&999u32.to_le_bytes());
        assert!(matches!(
            decode(&blob),
            Err(FormatError::LengthMismatch { declared: 999, .. })
        ));
    }

    #[test]
    fn rejects_corrupt_payload() {
        let mut blob = encode(&sample());
        let last = blob.len() - 1;
        blob[last] ^= 0xff;
        assert!(matches!(
            decode(&blob),
            Err(FormatError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn crc32_matches_known_vector() {
        // The canonical CRC-32 check value for "123456789".
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
