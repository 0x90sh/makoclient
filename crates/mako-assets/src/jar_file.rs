use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::sync::Arc;

const BUFFER: usize = 64 * 1024;

/// A file that several threads read at once: clones share the open file, each with its own place
/// in it.
pub(crate) struct JarFile(BufReader<Place>);

impl JarFile {
    pub(crate) fn new(file: File) -> io::Result<Self> {
        let len = file.metadata()?.len();
        Ok(Self(BufReader::with_capacity(
            BUFFER,
            Place {
                file: Arc::new(file),
                at: 0,
                len,
            },
        )))
    }
}

impl Clone for JarFile {
    fn clone(&self) -> Self {
        let place = self.0.get_ref();
        let unread = self.0.buffer().len() as u64;
        Self(BufReader::with_capacity(
            BUFFER,
            Place {
                file: Arc::clone(&place.file),
                at: place.at - unread,
                len: place.len,
            },
        ))
    }
}

impl Read for JarFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for JarFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

struct Place {
    file: Arc<File>,
    at: u64,
    len: u64,
}

impl Read for Place {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(windows)]
        let read = std::os::windows::fs::FileExt::seek_read(&*self.file, buf, self.at)?;
        #[cfg(unix)]
        let read = std::os::unix::fs::FileExt::read_at(&*self.file, buf, self.at)?;
        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for Place {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_read_the_same_file_on_their_own() {
        let path = std::env::temp_dir().join(format!("mako-jar-file-{}", std::process::id()));
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let mut first = JarFile::new(File::open(&path).unwrap()).unwrap();
        let mut head = [0; 10];
        first.read_exact(&mut head).unwrap();
        let mut second = first.clone();
        assert_eq!(second.stream_position().unwrap(), 10);
        second.seek(SeekFrom::End(-5)).unwrap();
        let mut tail = Vec::new();
        second.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, bytes[bytes.len() - 5..]);
        let mut rest = Vec::new();
        first.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, bytes[10..]);
        assert!(first.seek(SeekFrom::Current(-300_000)).is_err());
        drop((first, second));
        let _ = std::fs::remove_file(path);
    }
}
