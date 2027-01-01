use sha2::{Digest, Sha256};

use crate::hex::hex;

/// The image formats a receipt can be sent in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoFormat {
    Jpeg,
    Png,
    WebP,
}

/// A photo of a receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Photo {
    bytes: Vec<u8>,
    format: PhotoFormat,
}

/// Why a file cannot be used as a photo of a receipt.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PhotoError {
    #[error("the photo is not a JPEG, PNG or WebP image; a HEIC photo has to be converted first")]
    UnknownFormat,
    #[error("the photo is {0} bytes, and at most {max} can be read", max = Photo::MAX_BYTES)]
    TooLarge(usize),
}

impl Photo {
    /// What fits in the 10 MB that a model takes, once encoded as base64.
    pub const MAX_BYTES: usize = 7_500_000;

    /// Recognises the format from the content, not from a file name.
    ///
    /// # Errors
    /// [`PhotoError`].
    pub fn new(bytes: Vec<u8>) -> Result<Self, PhotoError> {
        let format = match bytes.as_slice() {
            [0xff, 0xd8, 0xff, ..] => PhotoFormat::Jpeg,
            [0x89, b'P', b'N', b'G', ..] => PhotoFormat::Png,
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..,
            ] => PhotoFormat::WebP,
            _ => return Err(PhotoError::UnknownFormat),
        };
        if bytes.len() > Self::MAX_BYTES {
            return Err(PhotoError::TooLarge(bytes.len()));
        }
        Ok(Photo { bytes, format })
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[must_use]
    pub fn format(&self) -> PhotoFormat {
        self.format
    }

    #[must_use]
    pub fn hash(&self) -> PhotoHash {
        PhotoHash(hex(&Sha256::digest(&self.bytes)))
    }
}

/// The SHA-256 of a photo, which tells whether the same file came before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoHash(String);

impl PhotoHash {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
