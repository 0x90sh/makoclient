use std::io::{Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

use crate::codec::{read_var_int, var_int_len, write_var_int};
use crate::error::{Error, Result};

pub const MAX_FRAME_LEN: usize = 2 * 1024 * 1024;
pub const MAX_DECOMPRESSED_LEN: usize = 8 * 1024 * 1024;

#[derive(Debug)]
pub struct FrameScratch {
    body: Vec<u8>,
    payload: Vec<u8>,
    compressed: Vec<u8>,
    decompress: Decompress,
    compress: Compress,
}

impl Default for FrameScratch {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameScratch {
    pub fn new() -> Self {
        Self {
            body: Vec::with_capacity(4096),
            payload: Vec::with_capacity(4096),
            compressed: Vec::with_capacity(4096),
            decompress: Decompress::new(true),
            compress: Compress::new(Compression::default(), true),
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

    pub fn decode(&self, body: &[u8]) -> Result<Vec<u8>> {
        if self.threshold.is_none() {
            return Ok(body.to_vec());
        }
        let mut rest = body;
        let data_len = read_var_int(&mut rest)?;
        if data_len == 0 {
            return Ok(rest.to_vec());
        }
        let data_len =
            usize::try_from(data_len).map_err(|_| Error::NegativeLength(i64::from(data_len)))?;
        if data_len > MAX_DECOMPRESSED_LEN {
            return Err(Error::DecompressedTooLarge(data_len));
        }
        let mut out = Vec::with_capacity(data_len);
        ZlibDecoder::new(rest)
            .take(data_len as u64 + 1)
            .read_to_end(&mut out)
            .map_err(Error::Zlib)?;
        if out.len() != data_len {
            return Err(Error::DecompressedLengthMismatch {
                declared: data_len,
                actual: out.len(),
            });
        }
        Ok(out)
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
        scratch.compress.reset();
        scratch.compressed.clear();
        loop {
            let in_pos = scratch.compress.total_in() as usize;
            if scratch.compressed.capacity() == scratch.compressed.len() {
                scratch.compressed.reserve((payload.len() - in_pos).max(64));
            }
            let status = scratch
                .compress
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
        if self.threshold.is_none() {
            scratch.payload.clear();
            scratch.payload.extend_from_slice(body);
            return Ok(());
        }
        let mut rest = body;
        let data_len = read_var_int(&mut rest)?;
        if data_len == 0 {
            scratch.payload.clear();
            scratch.payload.extend_from_slice(rest);
            return Ok(());
        }
        let data_len =
            usize::try_from(data_len).map_err(|_| Error::NegativeLength(i64::from(data_len)))?;
        if data_len > MAX_DECOMPRESSED_LEN {
            return Err(Error::DecompressedTooLarge(data_len));
        }
        scratch.decompress.reset(true);
        scratch.payload.clear();
        scratch.payload.reserve(data_len + 1);
        loop {
            let in_pos = scratch.decompress.total_in() as usize;
            let out_before = scratch.payload.len();
            if scratch.payload.len() > data_len {
                break;
            }
            if scratch.payload.capacity() == scratch.payload.len() {
                scratch
                    .payload
                    .reserve((data_len + 1 - scratch.payload.len()).max(64));
            }
            let status = scratch
                .decompress
                .decompress_vec(
                    &rest[in_pos..],
                    &mut scratch.payload,
                    FlushDecompress::Finish,
                )
                .map_err(|e| {
                    Error::Zlib(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
                })?;
            match status {
                Status::StreamEnd => break,
                Status::Ok | Status::BufError => {
                    if scratch.payload.len() > data_len {
                        break;
                    }
                    if scratch.decompress.total_in() as usize == in_pos
                        && scratch.payload.len() == out_before
                    {
                        return Err(Error::Zlib(std::io::Error::from(
                            std::io::ErrorKind::UnexpectedEof,
                        )));
                    }
                }
            }
        }
        if scratch.payload.len() != data_len {
            return Err(Error::DecompressedLengthMismatch {
                declared: data_len,
                actual: scratch.payload.len(),
            });
        }
        Ok(())
    }

    pub fn read_frame_into<R: Read>(&self, r: &mut R, scratch: &mut FrameScratch) -> Result<()> {
        let len = read_var_int(r)?;
        let len = usize::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))?;
        check_frame_len(len)?;
        scratch.body.clear();
        let reserve = len.min(65536);
        if scratch.body.capacity() < reserve {
            scratch.body.reserve(reserve - scratch.body.capacity());
        }
        let read = r.take(len as u64).read_to_end(&mut scratch.body)?;
        if read != len {
            return Err(Error::UnexpectedEof);
        }
        let body = std::mem::take(&mut scratch.body);
        let result = self.decode_into(&body, scratch);
        scratch.body = body;
        result
    }

    pub fn read_frame<R: Read>(&self, r: &mut R) -> Result<Vec<u8>> {
        let len = read_var_int(r)?;
        let len = usize::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))?;
        check_frame_len(len)?;
        let mut body = Vec::with_capacity(len.min(65536));
        let read = r.take(len as u64).read_to_end(&mut body)?;
        if read != len {
            return Err(Error::UnexpectedEof);
        }
        self.decode(&body)
    }

    pub fn write_frame<W: Write>(&self, w: &mut W, payload: &[u8]) -> Result<()> {
        let mut out = Vec::with_capacity(payload.len() + 8);
        self.encode(payload, &mut out)?;
        w.write_all(&out)?;
        Ok(())
    }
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
}
