use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::decode::{DecodeError, Sample, decode_any};

pub const MAX_USER_SOUND_BYTES: u64 = 4 << 20;
pub const MAX_USER_SOUND_SECONDS: usize = 10;

#[derive(Debug, thiserror::Error)]
pub enum UserSoundError {
    #[error("cannot read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the file is bigger than 4 MB")]
    TooLarge,
    #[error("the sound is longer than 10 seconds")]
    TooLong,
    #[error("the file has no sound in it")]
    Empty,
    #[error(transparent)]
    Decode(#[from] DecodeError),
}

/// Reads and decodes a sound file of the player's own: `.wav` or Ogg Vorbis, with limits on its size and length.
pub fn load_user_sound(path: &Path) -> Result<Sample, UserSoundError> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput).into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_USER_SOUND_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_USER_SOUND_BYTES {
        return Err(UserSoundError::TooLarge);
    }
    let sample = decode_any(&bytes)?;
    if sample.data.is_empty() {
        return Err(UserSoundError::Empty);
    }
    if sample.frames() > sample.rate as usize * MAX_USER_SOUND_SECONDS {
        return Err(UserSoundError::TooLong);
    }
    Ok(sample)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn wav(rate: u32, samples: usize) -> Vec<u8> {
        let size = samples as u32 * 2;
        let mut out = b"RIFF".to_vec();
        out.extend((36 + size).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * 2).to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(size.to_le_bytes());
        out.resize(out.len() + size as usize, 1);
        out
    }

    fn load(name: &str, bytes: &[u8]) -> Result<Sample, UserSoundError> {
        let path =
            std::env::temp_dir().join(format!("mako-user-sound-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let loaded = load_user_sound(&path);
        std::fs::remove_file(path).unwrap();
        loaded
    }

    #[test]
    fn a_short_wav_or_ogg_loads() {
        assert_eq!(load("short.wav", &wav(8_000, 800)).unwrap().frames(), 800);
        let ogg = include_bytes!("../tests/fixtures/sine-mono.ogg");
        assert_eq!(load("short.ogg", ogg).unwrap().rate, 22_050);
    }

    #[test]
    fn a_file_over_a_limit_or_broken_is_refused() {
        assert!(matches!(
            load("long.wav", &wav(4_000, 4_000 * MAX_USER_SOUND_SECONDS + 1)),
            Err(UserSoundError::TooLong)
        ));
        let large = vec![0; MAX_USER_SOUND_BYTES as usize + 1];
        assert!(matches!(
            load("large.wav", &large),
            Err(UserSoundError::TooLarge)
        ));
        assert!(matches!(
            load("empty.wav", &wav(8_000, 0)),
            Err(UserSoundError::Empty)
        ));
        assert!(matches!(
            load("broken.ogg", b"not a sound"),
            Err(UserSoundError::Decode(_))
        ));
        assert!(load_user_sound(&std::env::temp_dir()).is_err());
    }
}
