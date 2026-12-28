use std::cell::RefCell;
use std::io::{BufReader, ErrorKind, Read, Write};

use flate2::write::ZlibEncoder;
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

use crate::codec::{read_exact_into, read_exact_vec, read_var_int, var_int_len, write_var_int};
use crate::crypto::{CipherReader, Decryptor};
use crate::error::{Error, Result};

pub const MAX_FRAME_LEN: usize = 2 * 1024 * 1024;
pub const MAX_DECOMPRESSED_LEN: usize = 8 * 1024 * 1024;

const MAX_LENGTH_BYTES: usize = 5;
const READ_BUFFER: usize = 64 * 1024;
/// Frames without a large one before the buffers of [`FrameReader`] go back to their small size.
const SHRINK_AFTER: u32 = 1024;
/// Room behind the declared size. The decompressor only uses its fast loop while this much output
/// space is left, which small packets would otherwise never have.
const INFLATE_SLACK: usize = 320;

thread_local! {
    static INFLATE: RefCell<Decompress> = RefCell::new(Decompress::new(true));
}

/// Reusable buffers for [`FrameCodec::encode_with`] and [`FrameCodec::read_frame_into`]. The
/// compressor and the decompressor are only made when a packet needs them, because they are large
/// and most users go one way only.
#[derive(Debug)]
pub struct FrameScratch {
    body: Vec<u8>,
    payload: Vec<u8>,
    compressed: Vec<u8>,
    decompress: Option<Decompress>,
    compress: Option<Compress>,
}

impl Default for FrameScratch {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameScratch {
    pub fn new() -> Self {
        Self {
            body: Vec::new(),
            payload: Vec::new(),
            compressed: Vec::with_capacity(4096),
            decompress: None,
            compress: None,
        }
    }

    pub fn payload(&self) -> &[u8] {
        &self.payload
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FrameCodec {
    threshold: Option<usize>,
}

enum Body<'a> {
    Plain(&'a [u8]),
    Zlib { len: usize, data: &'a [u8] },
}

impl FrameCodec {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_compression(&mut self, threshold: i32) {
        self.threshold = usize::try_from(threshold).ok();
    }

    pub fn compression_threshold(&self) -> Option<usize> {
        self.threshold
    }

    pub fn encode(&self, payload: &[u8], out: &mut Vec<u8>) -> Result<()> {
        let Some(threshold) = self.threshold else {
            check_frame_len(payload.len())?;
            write_var_int(out, payload.len() as i32);
            out.extend_from_slice(payload);
            return Ok(());
        };

        if payload.len() < threshold {
            let body_len = payload.len() + 1;
            check_frame_len(body_len)?;
            write_var_int(out, body_len as i32);
            out.push(0);
            out.extend_from_slice(payload);
            return Ok(());
        }

        if payload.len() > MAX_DECOMPRESSED_LEN {
            return Err(Error::DecompressedTooLarge(payload.len()));
        }
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(payload).map_err(Error::Zlib)?;
        let compressed = encoder.finish().map_err(Error::Zlib)?;
        let data_len = payload.len() as i32;
        let body_len = var_int_len(data_len) + compressed.len();
        check_frame_len(body_len)?;
        write_var_int(out, body_len as i32);
        write_var_int(out, data_len);
        out.extend_from_slice(&compressed);
        Ok(())
    }

    fn split_body<'a>(&self, body: &'a [u8]) -> Result<Body<'a>> {
        if self.threshold.is_none() {
            return Ok(Body::Plain(body));
        }
        let mut rest = body;
        let len = read_var_int(&mut rest)?;
        if len == 0 {
            return Ok(Body::Plain(rest));
        }
        let len = usize::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))?;
        if len > MAX_DECOMPRESSED_LEN {
            return Err(Error::DecompressedTooLarge(len));
        }
        Ok(Body::Zlib { len, data: rest })
    }

    pub fn decode(&self, body: &[u8]) -> Result<Vec<u8>> {
        match self.split_body(body)? {
            Body::Plain(payload) => Ok(payload.to_vec()),
            Body::Zlib { len, data } => inflate_vec(data, len),
        }
    }

    pub fn encode_with(
        &self,
        payload: &[u8],
        out: &mut Vec<u8>,
        scratch: &mut FrameScratch,
    ) -> Result<()> {
        let Some(threshold) = self.threshold else {
            check_frame_len(payload.len())?;
            write_var_int(out, payload.len() as i32);
            out.extend_from_slice(payload);
            return Ok(());
        };

        if payload.len() < threshold {
            let body_len = payload.len() + 1;
            check_frame_len(body_len)?;
            write_var_int(out, body_len as i32);
            out.push(0);
            out.extend_from_slice(payload);
            return Ok(());
        }

        if payload.len() > MAX_DECOMPRESSED_LEN {
            return Err(Error::DecompressedTooLarge(payload.len()));
        }
        let compress = scratch
            .compress
            .get_or_insert_with(|| Compress::new(Compression::default(), true));
        compress.reset();
        scratch.compressed.clear();
        loop {
            let in_pos = compress.total_in() as usize;
            if scratch.compressed.capacity() == scratch.compressed.len() {
                scratch.compressed.reserve((payload.len() - in_pos).max(64));
            }
            let status = compress
                .compress_vec(
                    &payload[in_pos..],
                    &mut scratch.compressed,
                    FlushCompress::Finish,
                )
                .map_err(|e| Error::Zlib(std::io::Error::other(e)))?;
            if status == Status::StreamEnd {
                break;
            }
        }
        let data_len = payload.len() as i32;
        let body_len = var_int_len(data_len) + scratch.compressed.len();
        check_frame_len(body_len)?;
        write_var_int(out, body_len as i32);
        write_var_int(out, data_len);
        out.extend_from_slice(&scratch.compressed);
        Ok(())
    }

    pub fn decode_into(&self, body: &[u8], scratch: &mut FrameScratch) -> Result<()> {
        match self.split_body(body)? {
            Body::Plain(payload) => {
                scratch.payload.clear();
                scratch.payload.extend_from_slice(payload);
                Ok(())
            }
            Body::Zlib { len, data } => {
                let inflate = scratch
                    .decompress
                    .get_or_insert_with(|| Decompress::new(true));
                inflate_into(inflate, data, len, &mut scratch.payload)
            }
        }
    }

    pub fn read_frame_into<R: Read>(&self, r: &mut R, scratch: &mut FrameScratch) -> Result<()> {
        let len = frame_len(read_var_int(r)?)?;
        let mut body = std::mem::take(&mut scratch.body);
        let result =
            read_exact_into(r, len, &mut body).and_then(|()| self.decode_into(&body, scratch));
        scratch.body = body;
        result
    }

    pub fn read_frame<R: Read>(&self, r: &mut R) -> Result<Vec<u8>> {
        let len = frame_len(read_var_int(r)?)?;
        let mut body = read_exact_vec(r, len)?;
        match self.split_body(&body)? {
            Body::Plain(payload) => {
                let header = body.len() - payload.len();
                body.drain(..header);
                Ok(body)
            }
            Body::Zlib { len, data } => inflate_vec(data, len),
        }
    }

    pub fn write_frame<W: Write>(&self, w: &mut W, payload: &[u8]) -> Result<()> {
        let mut out = Vec::with_capacity(payload.len() + 8);
        self.encode(payload, &mut out)?;
        w.write_all(&out)?;
        Ok(())
    }
}

/// Reads frames from a connection after the login. One buffer is filled straight from the socket
/// and decrypted in place, so a read usually brings in many packets, and a packet that is not
/// compressed is handed out without a copy.
pub struct FrameReader<R> {
    inner: R,
    cipher: Option<Decryptor>,
    buf: Vec<u8>,
    start: usize,
    end: usize,
    payload: Vec<u8>,
    inflate: Option<Decompress>,
    small_frames: u32,
}

impl<R: Read> FrameReader<R> {
    /// Takes over a reader that was used for the login, with the bytes it has already buffered.
    pub fn new(reader: CipherReader<BufReader<R>>) -> Self {
        let (inner, mut buf, cipher) = reader.into_parts();
        let end = buf.len();
        buf.resize(end.max(READ_BUFFER), 0);
        Self {
            inner,
            cipher,
            buf,
            start: 0,
            end,
            payload: Vec::new(),
            inflate: None,
            small_frames: 0,
        }
    }

    pub fn next_frame(&mut self, codec: &FrameCodec) -> Result<&[u8]> {
        self.shrink_when_idle();
        let len = self.read_len()?;
        self.fill(len)?;
        let body = &self.buf[self.start..self.start + len];
        self.start += len;
        let body = codec.split_body(body)?;
        let size = match &body {
            Body::Plain(_) => len,
            Body::Zlib { len: inflated, .. } => len.max(*inflated),
        };
        self.small_frames = if size > READ_BUFFER {
            0
        } else {
            self.small_frames.saturating_add(1)
        };
        match body {
            Body::Plain(payload) => Ok(payload),
            Body::Zlib { len, data } => {
                let inflate = self.inflate.get_or_insert_with(|| Decompress::new(true));
                inflate_into(inflate, data, len, &mut self.payload)?;
                Ok(&self.payload)
            }
        }
    }

    fn read_len(&mut self) -> Result<usize> {
        let mut value = 0u32;
        for i in 0..MAX_LENGTH_BYTES {
            self.fill(i + 1)?;
            let byte = self.buf[self.start + i];
            value |= u32::from(byte & 0x7f) << (7 * i);
            if byte & 0x80 == 0 {
                self.start += i + 1;
                return frame_len(value as i32);
            }
        }
        Err(Error::VarIntTooLong)
    }

    /// Reads until at least `needed` bytes are buffered. The buffer only grows once it is full of
    /// received bytes, never because of a declared length alone.
    fn fill(&mut self, needed: usize) -> Result<()> {
        if self.end - self.start >= needed {
            return Ok(());
        }
        self.buf.copy_within(self.start..self.end, 0);
        self.end -= self.start;
        self.start = 0;
        while self.end < needed {
            if self.end == self.buf.len() {
                self.buf.resize((self.end * 2).min(MAX_FRAME_LEN), 0);
            }
            let read = match self.inner.read(&mut self.buf[self.end..]) {
                Ok(0) => return Err(Error::UnexpectedEof),
                Ok(read) => read,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            };
            if let Some(cipher) = &mut self.cipher {
                cipher.decrypt(&mut self.buf[self.end..self.end + read]);
            }
            self.end += read;
        }
        Ok(())
    }

    fn shrink_when_idle(&mut self) {
        if self.small_frames < SHRINK_AFTER || self.start != self.end {
            return;
        }
        self.small_frames = 0;
        if self.buf.len() > READ_BUFFER {
            self.buf = vec![0; READ_BUFFER];
            self.start = 0;
            self.end = 0;
        }
        if self.payload.capacity() > READ_BUFFER + INFLATE_SLACK {
            self.payload = Vec::new();
        }
    }
}

fn inflate_vec(data: &[u8], len: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    INFLATE.with_borrow_mut(|inflate| inflate_into(inflate, data, len, &mut out))?;
    Ok(out)
}

fn inflate_into(
    inflate: &mut Decompress,
    data: &[u8],
    len: usize,
    out: &mut Vec<u8>,
) -> Result<()> {
    inflate.reset(true);
    out.clear();
    out.reserve(len + INFLATE_SLACK);
    loop {
        let read = inflate.total_in() as usize;
        let written = out.len();
        let status = inflate
            .decompress_vec(&data[read..], out, FlushDecompress::Finish)
            .map_err(|e| Error::Zlib(std::io::Error::new(ErrorKind::InvalidData, e)))?;
        if status == Status::StreamEnd || out.len() > len {
            break;
        }
        if inflate.total_in() as usize == read && out.len() == written {
            return Err(Error::Zlib(std::io::Error::from(ErrorKind::UnexpectedEof)));
        }
    }
    if out.len() != len {
        return Err(Error::DecompressedLengthMismatch {
            declared: len,
            actual: out.len(),
        });
    }
    Ok(())
}

fn frame_len(len: i32) -> Result<usize> {
    let len = usize::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))?;
    check_frame_len(len)?;
    Ok(len)
}

fn check_frame_len(len: usize) -> Result<()> {
    if len > MAX_FRAME_LEN {
        Err(Error::FrameTooLarge(len))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn uncompressed_round_trip() {
        let codec = FrameCodec::new();
        let payload = sample(300);
        let mut wire = Vec::new();
        codec.encode(&payload, &mut wire).unwrap();
        assert_eq!(&wire[..2], &[0xac, 0x02]);
        assert_eq!(codec.read_frame(&mut &wire[..]).unwrap(), payload);
    }

    #[test]
    fn compressed_below_threshold_round_trip() {
        let mut codec = FrameCodec::new();
        codec.set_compression(256);
        let payload = sample(10);
        let mut wire = Vec::new();
        codec.encode(&payload, &mut wire).unwrap();
        assert_eq!(wire[0] as usize, payload.len() + 1);
        assert_eq!(wire[1], 0);
        assert_eq!(codec.read_frame(&mut &wire[..]).unwrap(), payload);
    }

    #[test]
    fn compressed_above_threshold_round_trip() {
        let mut codec = FrameCodec::new();
        codec.set_compression(64);
        let payload = vec![7u8; 5000];
        let mut wire = Vec::new();
        codec.encode(&payload, &mut wire).unwrap();
        assert!(wire.len() < payload.len());
        assert_eq!(codec.read_frame(&mut &wire[..]).unwrap(), payload);
    }

    #[test]
    fn two_frames_in_one_stream() {
        let mut codec = FrameCodec::new();
        codec.set_compression(32);
        let a = sample(5);
        let b = vec![1u8; 400];
        let mut wire = Vec::new();
        codec.encode(&a, &mut wire).unwrap();
        codec.encode(&b, &mut wire).unwrap();
        let mut r = &wire[..];
        assert_eq!(codec.read_frame(&mut r).unwrap(), a);
        assert_eq!(codec.read_frame(&mut r).unwrap(), b);
        assert!(r.is_empty());
    }

    #[test]
    fn negative_threshold_disables_compression() {
        let mut codec = FrameCodec::new();
        codec.set_compression(64);
        codec.set_compression(-1);
        assert_eq!(codec.compression_threshold(), None);
    }

    #[test]
    fn oversize_frame_rejected() {
        let codec = FrameCodec::new();
        let mut wire = Vec::new();
        write_var_int(&mut wire, (MAX_FRAME_LEN + 1) as i32);
        assert!(matches!(
            codec.read_frame(&mut &wire[..]),
            Err(Error::FrameTooLarge(_))
        ));
        let payload = vec![0u8; MAX_FRAME_LEN + 1];
        assert!(matches!(
            codec.encode(&payload, &mut Vec::new()),
            Err(Error::FrameTooLarge(_))
        ));
    }

    #[test]
    fn negative_frame_length_rejected() {
        let codec = FrameCodec::new();
        let mut wire = Vec::new();
        write_var_int(&mut wire, -5);
        assert!(matches!(
            codec.read_frame(&mut &wire[..]),
            Err(Error::NegativeLength(-5))
        ));
    }

    #[test]
    fn truncated_frame_rejected() {
        let codec = FrameCodec::new();
        let wire = [10u8, 1, 2, 3];
        assert!(matches!(
            codec.read_frame(&mut &wire[..]),
            Err(Error::UnexpectedEof)
        ));
    }

    #[test]
    fn oversize_decompressed_rejected() {
        let mut codec = FrameCodec::new();
        codec.set_compression(1);
        let mut body = Vec::new();
        write_var_int(&mut body, (MAX_DECOMPRESSED_LEN + 1) as i32);
        body.extend_from_slice(&[0x78, 0x9c]);
        assert!(matches!(
            codec.decode(&body),
            Err(Error::DecompressedTooLarge(_))
        ));
    }

    #[test]
    fn decompressed_length_mismatch_rejected() {
        let mut codec = FrameCodec::new();
        codec.set_compression(1);
        let payload = vec![3u8; 100];
        let mut wire = Vec::new();
        codec.encode(&payload, &mut wire).unwrap();
        let mut r = &wire[..];
        let _ = read_var_int(&mut r).unwrap();
        let mut body = Vec::new();
        write_var_int(&mut body, 50);
        let mut after = r;
        let _ = read_var_int(&mut after).unwrap();
        body.extend_from_slice(after);
        assert!(matches!(
            codec.decode(&body),
            Err(Error::DecompressedLengthMismatch { .. })
        ));
    }

    #[test]
    fn garbage_zlib_rejected() {
        let mut codec = FrameCodec::new();
        codec.set_compression(1);
        let body = [10u8, 0xde, 0xad, 0xbe, 0xef];
        assert!(matches!(codec.decode(&body), Err(Error::Zlib(_))));
    }

    fn noise(len: usize) -> Vec<u8> {
        let mut state = 0x9e37_79b9u32;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect()
    }

    fn frame_reader<R: Read>(inner: R) -> FrameReader<R> {
        FrameReader::new(CipherReader::new(BufReader::new(inner)))
    }

    #[test]
    fn scratch_roundtrip_and_errors_match_codec() {
        let mut codec = FrameCodec::new();
        let mut scratch = FrameScratch::new();
        let small = sample(12);
        let large = vec![9u8; 8192];

        for threshold in [-1, 64] {
            codec.set_compression(threshold);
            let mut wire = Vec::new();
            codec.encode_with(&small, &mut wire, &mut scratch).unwrap();
            codec.encode_with(&large, &mut wire, &mut scratch).unwrap();

            let mut r = &wire[..];
            codec.read_frame_into(&mut r, &mut scratch).unwrap();
            assert_eq!(scratch.payload(), small.as_slice());
            codec.read_frame_into(&mut r, &mut scratch).unwrap();
            assert_eq!(scratch.payload(), large.as_slice());
            assert!(r.is_empty());
        }

        let mut oversize = Vec::new();
        write_var_int(&mut oversize, (MAX_DECOMPRESSED_LEN + 1) as i32);
        oversize.extend_from_slice(&[0x78, 0x9c]);
        assert!(matches!(
            codec.decode_into(&oversize, &mut scratch),
            Err(Error::DecompressedTooLarge(_))
        ));

        let mut wire = Vec::new();
        codec.encode_with(&large, &mut wire, &mut scratch).unwrap();
        let mut r = &wire[..];
        let _ = read_var_int(&mut r).unwrap();
        let mut bad_len = Vec::new();
        write_var_int(&mut bad_len, 100);
        let mut after = r;
        let _ = read_var_int(&mut after).unwrap();
        bad_len.extend_from_slice(after);
        assert!(matches!(
            codec.decode_into(&bad_len, &mut scratch),
            Err(Error::DecompressedLengthMismatch { .. })
        ));
    }

    #[test]
    fn the_frame_reader_round_trips_and_rejects_bad_zlib_bodies() {
        let mut codec = FrameCodec::new();
        let mut scratch = FrameScratch::new();
        let small = sample(12);
        let large = vec![9u8; 8192];

        for threshold in [-1, 64] {
            codec.set_compression(threshold);
            let mut wire = Vec::new();
            codec.encode_with(&small, &mut wire, &mut scratch).unwrap();
            codec.encode_with(&large, &mut wire, &mut scratch).unwrap();

            let mut reader = frame_reader(&wire[..]);
            assert_eq!(reader.next_frame(&codec).unwrap(), small.as_slice());
            assert_eq!(reader.next_frame(&codec).unwrap(), large.as_slice());
            assert!(matches!(
                reader.next_frame(&codec),
                Err(Error::UnexpectedEof)
            ));
        }

        let framed = |body: &[u8]| {
            let mut wire = Vec::new();
            write_var_int(&mut wire, body.len() as i32);
            wire.extend_from_slice(body);
            wire
        };
        let mut oversize = Vec::new();
        write_var_int(&mut oversize, (MAX_DECOMPRESSED_LEN + 1) as i32);
        oversize.extend_from_slice(&[0x78, 0x9c]);
        assert!(matches!(
            frame_reader(&framed(&oversize)[..]).next_frame(&codec),
            Err(Error::DecompressedTooLarge(_))
        ));

        let mut wire = Vec::new();
        codec.encode_with(&large, &mut wire, &mut scratch).unwrap();
        let mut r = &wire[..];
        let _ = read_var_int(&mut r).unwrap();
        let mut after = r;
        let _ = read_var_int(&mut after).unwrap();
        let mut bad_len = Vec::new();
        write_var_int(&mut bad_len, 100);
        bad_len.extend_from_slice(after);
        assert!(matches!(
            frame_reader(&framed(&bad_len)[..]).next_frame(&codec),
            Err(Error::DecompressedLengthMismatch { .. })
        ));

        let mut cut = Vec::new();
        write_var_int(&mut cut, large.len() as i32);
        cut.extend_from_slice(&after[..after.len() / 2]);
        for result in [
            frame_reader(&framed(&cut)[..])
                .next_frame(&codec)
                .map(<[u8]>::to_vec),
            codec.decode(&cut),
        ] {
            assert!(matches!(result, Err(Error::Zlib(_))));
        }
    }

    /// Hands out at most `step` bytes per read, like a slow connection.
    struct Trickle<'a> {
        data: &'a [u8],
        step: usize,
    }

    impl Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let len = self.step.min(buf.len());
            self.data.read(&mut buf[..len])
        }
    }

    #[test]
    fn the_frame_reader_joins_split_and_large_frames_while_decrypting() {
        let secret = [3u8; crate::crypto::SECRET_LEN];
        let mut codec = FrameCodec::new();
        codec.set_compression(256);
        let frames = [
            sample(3),
            noise(300_000),
            sample(200),
            vec![5; 400_000],
            sample(90),
        ];
        let mut writer = crate::crypto::CipherWriter::new(Vec::new());
        writer.enable(&secret);
        for frame in &frames {
            codec.write_frame(&mut writer, frame).unwrap();
        }
        for step in [1, 1000, usize::MAX] {
            let mut reader = CipherReader::new(BufReader::new(Trickle {
                data: writer.get_ref(),
                step,
            }));
            reader.enable(&secret);
            let mut reader = FrameReader::new(reader);
            for frame in &frames {
                assert_eq!(reader.next_frame(&codec).unwrap(), frame.as_slice());
            }
        }
    }

    #[test]
    fn the_frame_reader_rejects_bad_lengths_like_the_codec() {
        let codec = FrameCodec::new();
        let mut oversize = Vec::new();
        write_var_int(&mut oversize, (MAX_FRAME_LEN + 1) as i32);
        assert!(matches!(
            frame_reader(&oversize[..]).next_frame(&codec),
            Err(Error::FrameTooLarge(_))
        ));
        let mut negative = Vec::new();
        write_var_int(&mut negative, -5);
        assert!(matches!(
            frame_reader(&negative[..]).next_frame(&codec),
            Err(Error::NegativeLength(-5))
        ));
        assert!(matches!(
            frame_reader(&[0x80u8; 6][..]).next_frame(&codec),
            Err(Error::VarIntTooLong)
        ));
        assert!(matches!(
            frame_reader(&[10u8, 1, 2, 3][..]).next_frame(&codec),
            Err(Error::UnexpectedEof)
        ));
    }

    #[test]
    fn a_declared_length_does_not_grow_the_buffer() {
        let mut wire = Vec::new();
        write_var_int(&mut wire, MAX_FRAME_LEN as i32);
        wire.extend_from_slice(&[1, 2, 3]);
        let mut reader = frame_reader(&wire[..]);
        assert!(reader.next_frame(&FrameCodec::new()).is_err());
        assert_eq!(reader.buf.len(), READ_BUFFER);
    }

    #[test]
    fn buffers_shrink_again_after_a_burst_of_large_frames() {
        let mut codec = FrameCodec::new();
        codec.set_compression(256);
        let mut wire = Vec::new();
        let noise = noise(300_000);
        codec.encode(&noise, &mut wire).unwrap();
        let small = sample(8);
        for _ in 0..SHRINK_AFTER + 2 {
            codec.encode(&small, &mut wire).unwrap();
        }
        let mut reader = frame_reader(&wire[..]);
        assert_eq!(reader.next_frame(&codec).unwrap().len(), noise.len());
        assert!(reader.buf.len() > READ_BUFFER && reader.payload.capacity() >= noise.len());
        for _ in 0..SHRINK_AFTER + 2 {
            assert_eq!(reader.next_frame(&codec).unwrap(), small.as_slice());
        }
        assert!(reader.next_frame(&codec).is_err());
        assert_eq!(reader.buf.len(), READ_BUFFER);
        assert!(reader.payload.capacity() <= READ_BUFFER + INFLATE_SLACK);
    }
}
