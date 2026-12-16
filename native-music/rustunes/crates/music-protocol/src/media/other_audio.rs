//! Non-ALAC classification from actual bytes, never from an extension. MPEG-1
//! Layer III has its own layout record: ID3v2.3/2.4 (optional),
//! consecutive frames, optional ID3v1, every frame header and extent checked.
//! Every other format the phone takes is read by [`crate::media::container`]
//! into its encoded identity. Audio is not decoded.
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    path::Path,
};
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_DIAGNOSTIC_SCAN_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ID3_PREFIX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ID3_PREFIX_TAGS: usize = 16;
use std::io::{Read, Seek, SeekFrom};

#[derive(Clone, PartialEq, Eq)]
pub enum OtherCodec {
    /// AAC, HE-AAC, xHE-AAC, FLAC, WAV, AIFF, MPEG-2 and 2.5 Layer III.
    Encoded(crate::media::fingerprint::EncodedAudio),
    Mpeg1Layer3 {
        sample_rate: u32,
        channels: u8,
        frame_count: u32,
        audio_offset: u64,
        audio_bytes: u64,
        trailing_tag_bytes: u32,
    },
    /// A device-library file whose complete bytes were hashed but whose audio
    /// layout could not be classified. Never produced for an import source.
    Opaque,
}

impl OtherCodec {
    pub fn format(&self) -> Option<crate::media::format::Format> {
        match self {
            Self::Encoded(e) => Some(e.format),
            Self::Mpeg1Layer3 { .. } => Some(crate::media::format::Format::Mpeg1Layer3),
            Self::Opaque => None,
        }
    }

    pub fn codec_label(&self) -> &'static str {
        self.format()
            .map_or("opaque_audio", crate::media::format::Format::codec_label)
    }
}

pub fn read(path: &Path) -> Result<(u64, [u8; 32], OtherCodec)> {
    let before = fs::symlink_metadata(path)?;
    ensure!(
        before.file_type().is_file() && (1..=MAX_FILE_BYTES).contains(&before.len()),
        "other audio must be bounded regular nonsymlink file"
    );
    let mut file = File::open(path)?;
    let opened = file.metadata()?;
    ensure!(same(&before, &opened)?, "other audio changed before open");
    let codec = inspect(&mut file, opened.len())?;
    file.seek(SeekFrom::Start(0))?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 65536];
    let mut total = 0u64;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total += count as u64;
        ensure!(total <= opened.len(), "other audio grew during hash");
        digest.update(&buffer[..count]);
    }
    ensure!(
        total == opened.len()
            && same(&opened, &file.metadata()?)?
            && same(&opened, &fs::symlink_metadata(path)?)?,
        "other audio changed during classification"
    );
    Ok((total, digest.finalize().into(), codec))
}

/// Hash a bounded regular file without claiming an audio format.
pub fn read_opaque_identity(path: &Path) -> Result<(u64, [u8; 32])> {
    let before = fs::symlink_metadata(path)?;
    ensure!(
        before.file_type().is_file() && (1..=MAX_FILE_BYTES).contains(&before.len()),
        "opaque audio must be a bounded regular nonsymlink file"
    );
    let mut file = File::open(path)?;
    let opened = file.metadata()?;
    ensure!(same(&before, &opened)?, "opaque audio changed before open");
    let mut digest = Sha256::new();
    let mut buffer = [0; 65536];
    let mut total = 0u64;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total += count as u64;
        ensure!(total <= opened.len(), "opaque audio grew during hash");
        digest.update(&buffer[..count]);
    }
    ensure!(
        total == opened.len()
            && same(&opened, &file.metadata()?)?
            && same(&opened, &fs::symlink_metadata(path)?)?,
        "opaque audio changed during hash"
    );
    Ok((total, digest.finalize().into()))
}
use super::held_source::same_observed_file as same;

pub fn inspect(input: &mut (impl Read + Seek), size: u64) -> Result<OtherCodec> {
    ensure!(
        (8..=MAX_FILE_BYTES).contains(&size),
        "unsupported MPEG input size"
    );
    if size >= 12 {
        if let Some(layout) = crate::media::container::inspect(input, size)? {
            return Ok(OtherCodec::Encoded(layout.encoded));
        }
    }
    let mut first = [0; 10];
    let mut start = 0u64;
    let mut tag_count = 0usize;
    loop {
        if size - start < first.len() as u64 {
            break;
        }
        input.seek(SeekFrom::Start(start))?;
        input.read_exact(&mut first)?;
        if &first[..3] != b"ID3" {
            break;
        }
        tag_count += 1;
        ensure!(
            tag_count <= MAX_ID3_PREFIX_TAGS,
            "too many leading ID3 tags"
        );
        ensure!(
            matches!(first[3], 3 | 4) && first[4] == 0 && first[6..].iter().all(|b| b & 0x80 == 0),
            "unsupported ID3 header"
        );
        let allowed = if first[3] == 3 { 0xe0 } else { 0xf0 };
        ensure!(first[5] & !allowed == 0, "reserved ID3 flags");
        let tag_size = first[6..]
            .iter()
            .fold(0u64, |size, byte| (size << 7) | u64::from(*byte));
        ensure!(tag_size <= 16 * 1024 * 1024, "ID3 span exceeds bound");
        let tag_bytes = 10 + tag_size;
        if first[3] == 4 && first[5] & 0x10 != 0 {
            ensure!(start + tag_bytes + 10 <= size, "truncated ID3 footer");
            input.seek(SeekFrom::Start(start + tag_bytes))?;
            let mut footer = [0; 10];
            input.read_exact(&mut footer)?;
            ensure!(
                &footer[..3] == b"3DI" && footer[3..] == first[3..],
                "invalid ID3 footer"
            );
        }
        start = start
            .checked_add(tag_bytes)
            .and_then(|bytes| {
                bytes.checked_add(u64::from(first[3] == 4 && first[5] & 0x10 != 0) * 10)
            })
            .context("ID3 prefix length overflow")?;
        ensure!(
            start <= MAX_ID3_PREFIX_BYTES && start <= size,
            "ID3 prefix exceeds bound"
        );
    }
    let mut end = size;
    let mut trailing = 0u32;
    if size >= 128 {
        input.seek(SeekFrom::Start(size - 128))?;
        let mut marker = [0; 3];
        input.read_exact(&mut marker)?;
        if &marker == b"TAG" {
            end -= 128;
            trailing = 128;
        }
    }
    if let Some((ape_start, ape_bytes)) = inspect_apev2_footer(input, start, end)? {
        end = ape_start;
        trailing = trailing
            .checked_add(ape_bytes)
            .context("trailing tag byte count overflow")?;
    }
    ensure!(start < end, "MPEG audio span absent");
    let mut offset = start;
    let mut frame_count = 0u32;
    let mut shape = None;
    while offset < end {
        ensure!(
            frame_count < 2_000_000 && end - offset >= 4,
            "MPEG frame count/truncation bound"
        );
        input.seek(SeekFrom::Start(offset))?;
        let mut bytes = [0; 4];
        input.read_exact(&mut bytes)?;
        let word = u32::from_be_bytes(bytes);
        let sync = word >> 21 == 0x7ff;
        let version = (word >> 19) & 3;
        let layer = (word >> 17) & 3;
        let candidate_offset = (!sync)
            .then(|| find_mpeg1_layer3_candidate(input, start, size))
            .transpose()?
            .flatten();
        if !sync
            && let Some(candidate) = candidate_offset
            && candidate > offset
            && candidate - offset <= MAX_DIAGNOSTIC_SCAN_BYTES
        {
            // Keep the opaque prefix in the original file and full-file digest.
            // Only accept this offset if the strict frame walk below validates to EOF.
            start = candidate;
            offset = start;
            continue;
        }
        if !sync && let Some(trailing_bytes) = inspect_apev2_header_at(input, offset, end)? {
            trailing = trailing
                .checked_add(trailing_bytes)
                .context("trailing tag byte count overflow")?;
            end = offset;
            break;
        }
        let (prefix_kind, audio_start_kind) = if !sync {
            (
                Some(classify_prefix(input, 0, size)?),
                Some(classify_prefix(input, start, size)?),
            )
        } else {
            (None, None)
        };
        ensure!(
            sync && version == 3 && layer == 1,
            "not supported MPEG-1 Layer III frames (sync={sync}, version_code={version}, layer_code={layer}, audio_start={start}, failure_offset={offset}, verified_frames={frame_count}, remaining_bytes={}, failure_kind={}, ape_header={:?}, ape_tail={:?}, id3_tag_count={tag_count}, candidate_offset={candidate_offset:?}, prefix_kind={prefix_kind:?}, audio_start_kind={audio_start_kind:?})",
            end.saturating_sub(offset),
            classify_prefix(input, offset, size)?,
            apev2_header_facts(input, offset, size)?,
            apev2_tail_facts(input, offset, size)?,
        );
        let bitrate_index = (word >> 12) & 15;
        let rate_index = (word >> 10) & 3;
        ensure!(
            (1..=14).contains(&bitrate_index) && rate_index < 3 && word & 3 != 2,
            "reserved/free MPEG header"
        );
        let rate = [44100, 48000, 32000][rate_index as usize];
        let bitrate = [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ][bitrate_index as usize];
        let channels = if (word >> 6) & 3 == 3 { 1 } else { 2 };
        let current = (rate, channels);
        ensure!(
            shape.is_none_or(|old| old == current),
            "MPEG stream changes sample rate/channel count"
        );
        shape = Some(current);
        let length = u64::from(144000 * bitrate / rate + ((word >> 9) & 1));
        ensure!(
            length >= 4 && length <= end - offset,
            "truncated MPEG frame (offset={offset}, verified_frames={frame_count}, frame_bytes={length}, remaining_bytes={})",
            end.saturating_sub(offset),
        );
        offset += length;
        frame_count += 1;
    }
    ensure!(
        frame_count >= 2 && offset == end,
        "incomplete MPEG frame sequence"
    );
    let (sample_rate, channels) = shape.context("MPEG stream shape absent")?;
    Ok(OtherCodec::Mpeg1Layer3 {
        sample_rate,
        channels,
        frame_count,
        audio_offset: start,
        audio_bytes: end - start,
        trailing_tag_bytes: trailing,
    })
}

fn classify_prefix(input: &mut (impl Read + Seek), offset: u64, size: u64) -> Result<&'static str> {
    if size.saturating_sub(offset) < 8 {
        return Ok("short");
    }
    input.seek(SeekFrom::Start(offset))?;
    let mut prefix = [0; 8];
    input.read_exact(&mut prefix)?;
    Ok(match &prefix[..8] {
        b"APETAGEX" => "apev2",
        _ if &prefix[..3] == b"ID3" => "id3",
        _ if &prefix[..4] == b"RIFF" => "riff",
        _ if &prefix[4..8] == b"ftyp" => "isobmff",
        _ if &prefix[..4] == b"RIFF" => "riff",
        _ if &prefix[..4] == b"FORM" => "iff",
        _ if &prefix[..4] == b"fLaC" => "flac",
        _ if &prefix[..4] == b"OggS" => "ogg",
        _ => "unrecognized",
    })
}

/// Recognize a bounded APEv2 tag after the audio frames and before optional ID3v1.
/// The entire tag is structurally checked; its source bytes remain untouched.
fn inspect_apev2_footer(
    input: &mut (impl Read + Seek),
    audio_start: u64,
    end: u64,
) -> Result<Option<(u64, u32)>> {
    const FOOTER_BYTES: u64 = 32;
    const MAX_TAG_BYTES: u64 = 16 * 1024 * 1024;
    if end.saturating_sub(audio_start) < FOOTER_BYTES {
        return Ok(None);
    }
    let footer_offset = end - FOOTER_BYTES;
    input.seek(SeekFrom::Start(footer_offset))?;
    let mut footer = [0; FOOTER_BYTES as usize];
    input.read_exact(&mut footer)?;
    if &footer[..8] != b"APETAGEX" {
        return Ok(None);
    }
    let version = u32::from_le_bytes(footer[8..12].try_into()?);
    let tag_bytes = u64::from(u32::from_le_bytes(footer[12..16].try_into()?));
    let item_count = u32::from_le_bytes(footer[16..20].try_into()?);
    let flags = u32::from_le_bytes(footer[20..24].try_into()?);
    ensure!(version == 2000, "unsupported APE tag version");
    ensure!(
        (FOOTER_BYTES..=MAX_TAG_BYTES).contains(&tag_bytes),
        "APEv2 tag size exceeds bound"
    );
    ensure!(
        footer[24..].iter().all(|byte| *byte == 0),
        "APEv2 footer reserved bytes are nonzero"
    );
    let has_header = flags == 0x8000_0000;
    ensure!(flags == 0 || has_header, "unsupported APEv2 footer flags");
    let header_bytes = if has_header { FOOTER_BYTES } else { 0 };
    let total_bytes = tag_bytes
        .checked_add(header_bytes)
        .context("APEv2 total size overflow")?;
    ensure!(
        total_bytes <= end.saturating_sub(audio_start),
        "APEv2 tag overlaps audio start"
    );
    let tag_start = end - total_bytes;
    let item_start = tag_start + header_bytes;
    if has_header {
        input.seek(SeekFrom::Start(tag_start))?;
        let mut header = [0; FOOTER_BYTES as usize];
        input.read_exact(&mut header)?;
        ensure!(
            &header[..8] == b"APETAGEX"
                && u32::from_le_bytes(header[8..12].try_into()?) == version
                && u32::from_le_bytes(header[12..16].try_into()?) == u32::try_from(tag_bytes)?
                && u32::from_le_bytes(header[16..20].try_into()?) == item_count
                && u32::from_le_bytes(header[20..24].try_into()?) == (flags | 0x2000_0000)
                && header[24..].iter().all(|byte| *byte == 0),
            "APEv2 header/footer mismatch"
        );
    }
    ensure!(
        u64::from(item_count) <= (footer_offset - item_start) / 11,
        "APEv2 item count exceeds tag size"
    );
    let mut cursor = item_start;
    for _ in 0..item_count {
        ensure!(
            footer_offset.saturating_sub(cursor) >= 11,
            "truncated APEv2 item"
        );
        input.seek(SeekFrom::Start(cursor))?;
        let mut item_header = [0; 8];
        input.read_exact(&mut item_header)?;
        let value_bytes = u64::from(u32::from_le_bytes(item_header[..4].try_into()?));
        let item_flags = u32::from_le_bytes(item_header[4..].try_into()?);
        ensure!(
            item_flags & !7 == 0 && (item_flags >> 1) & 3 != 3,
            "unsupported APEv2 item flags"
        );
        cursor += 8;
        let mut key_bytes = 0u16;
        loop {
            ensure!(cursor < footer_offset, "unterminated APEv2 item key");
            input.seek(SeekFrom::Start(cursor))?;
            let mut byte = [0];
            input.read_exact(&mut byte)?;
            cursor += 1;
            if byte[0] == 0 {
                break;
            }
            ensure!((0x20..=0x7e).contains(&byte[0]), "invalid APEv2 item key");
            key_bytes += 1;
            ensure!(key_bytes <= 255, "APEv2 item key exceeds bound");
        }
        ensure!(key_bytes >= 2, "APEv2 item key is too short");
        ensure!(
            value_bytes <= footer_offset.saturating_sub(cursor),
            "APEv2 item value exceeds tag"
        );
        cursor += value_bytes;
    }
    ensure!(cursor == footer_offset, "unparsed bytes in APEv2 tag");
    Ok(Some((tag_start, u32::try_from(total_bytes)?)))
}

/// Validate a complete APEv2 header/footer tag at the exact end of MPEG frames.
/// Any bounded bytes following the validated tag stay opaque and remain hashed.
fn inspect_apev2_header_at(
    input: &mut (impl Read + Seek),
    offset: u64,
    end: u64,
) -> Result<Option<u32>> {
    const MAX_TRAILING_BYTES: u64 = 16 * 1024 * 1024;
    let Some((version, tag_bytes, _, flags, _)) = apev2_header_facts(input, offset, end)? else {
        return Ok(None);
    };
    if version != 2000 || flags != 0xa000_0000 || tag_bytes < 32 {
        return Ok(None);
    }
    let tag_end = offset
        .checked_add(32)
        .and_then(|start| start.checked_add(u64::from(tag_bytes)))
        .context("APEv2 header tag span overflow")?;
    ensure!(tag_end <= end, "APEv2 header tag exceeds trailing span");
    let Some((tag_start, tag_span)) = inspect_apev2_footer(input, offset, tag_end)? else {
        return Ok(None);
    };
    ensure!(
        tag_start == offset && tag_span == tag_bytes + 32,
        "APEv2 header/footer span mismatch"
    );
    let trailing_bytes = end - offset;
    ensure!(
        trailing_bytes <= MAX_TRAILING_BYTES,
        "opaque trailing span exceeds bound"
    );
    Ok(Some(u32::try_from(trailing_bytes)?))
}

/// Return only bounded APEv2 header fields for safe format diagnostics.
fn apev2_header_facts(
    input: &mut (impl Read + Seek),
    offset: u64,
    size: u64,
) -> Result<Option<(u32, u32, u32, u32, bool)>> {
    if size.saturating_sub(offset) < 32 {
        return Ok(None);
    }
    input.seek(SeekFrom::Start(offset))?;
    let mut header = [0; 32];
    input.read_exact(&mut header)?;
    if &header[..8] != b"APETAGEX" {
        return Ok(None);
    }
    Ok(Some((
        u32::from_le_bytes(header[8..12].try_into()?),
        u32::from_le_bytes(header[12..16].try_into()?),
        u32::from_le_bytes(header[16..20].try_into()?),
        u32::from_le_bytes(header[20..24].try_into()?),
        header[24..].iter().all(|byte| *byte == 0),
    )))
}

/// Inspect only the declared APEv2 footer position and marker after the tag.
fn apev2_tail_facts(
    input: &mut (impl Read + Seek),
    offset: u64,
    size: u64,
) -> Result<Option<(bool, &'static str, u64)>> {
    let Some((version, tag_bytes, _, _, _)) = apev2_header_facts(input, offset, size)? else {
        return Ok(None);
    };
    if version != 2000 || tag_bytes < 32 {
        return Ok(None);
    }
    let tag_bytes = u64::from(tag_bytes);
    let footer_offset = offset.saturating_add(tag_bytes);
    let tag_end = footer_offset.saturating_add(32);
    if tag_end > size {
        return Ok(Some((false, "short", 0)));
    }
    input.seek(SeekFrom::Start(footer_offset))?;
    let mut marker = [0; 8];
    input.read_exact(&mut marker)?;
    let has_footer = &marker == b"APETAGEX";
    Ok(Some((
        has_footer,
        classify_prefix(input, tag_end, size)?,
        size.saturating_sub(tag_end),
    )))
}

/// Find a bounded pair of plausible MPEG-1 Layer III frames.
/// This only proposes an offset; the strict frame walk must validate through EOF.
fn find_mpeg1_layer3_candidate(
    input: &mut (impl Read + Seek),
    start: u64,
    size: u64,
) -> Result<Option<u64>> {
    let scan_end = size.min(start.saturating_add(MAX_DIAGNOSTIC_SCAN_BYTES));
    let scan_len = usize::try_from(scan_end.saturating_sub(start))?;
    if scan_len < 8 {
        return Ok(None);
    }
    input.seek(SeekFrom::Start(start))?;
    let mut data = vec![0; scan_len];
    input.read_exact(&mut data)?;
    for offset in 0..=scan_len - 8 {
        let first = u32::from_be_bytes(data[offset..offset + 4].try_into()?);
        let version = (first >> 19) & 3;
        let layer = (first >> 17) & 3;
        let bitrate_index = (first >> 12) & 15;
        let rate_index = (first >> 10) & 3;
        if first >> 21 != 0x7ff
            || version != 3
            || layer != 1
            || !(1..=14).contains(&bitrate_index)
            || rate_index >= 3
            || first & 3 == 2
        {
            continue;
        }
        let sample_rate = [44100, 48000, 32000][rate_index as usize];
        let bitrate = [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ][bitrate_index as usize];
        let frame_len = usize::try_from(144000 * bitrate / sample_rate + ((first >> 9) & 1))?;
        let second_offset = offset + frame_len;
        if second_offset + 4 > data.len() {
            continue;
        }
        let second = u32::from_be_bytes(data[second_offset..second_offset + 4].try_into()?);
        if second >> 21 == 0x7ff && (second >> 19) & 3 == 3 && (second >> 17) & 3 == 1 {
            return Ok(Some(start + offset as u64));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn frames() -> Vec<u8> {
        let mut frame = vec![0; 417];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0]);
        [frame.clone(), frame].concat()
    }
    #[test]
    fn classifies_complete_header_sequence_and_explicit_tag_spans() {
        let audio = frames();
        let tagged = [
            b"ID3\x04\x00\x00\x00\x00\x00\x00".as_slice(),
            audio.as_slice(),
        ]
        .concat();
        for (bytes, start) in [(audio, 0), (tagged, 10)] {
            let codec = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
            assert!(
                codec
                    == OtherCodec::Mpeg1Layer3 {
                        sample_rate: 44100,
                        channels: 2,
                        frame_count: 2,
                        audio_offset: start,
                        audio_bytes: 834,
                        trailing_tag_bytes: 0
                    }
            );
        }
    }
    #[test]
    fn classifies_consecutive_id3v24_tags_before_mpeg_frames() {
        let tag = [
            b"ID3\x04\x00\x00\x00\x00\x00\x0c".as_slice(),
            b"TIT2\x00\x00\x00\x02\x00\x00\0x".as_slice(),
        ]
        .concat();
        let bytes = [tag.as_slice(), tag.as_slice(), frames().as_slice()].concat();
        let codec = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert!(
            codec
                == OtherCodec::Mpeg1Layer3 {
                    sample_rate: 44100,
                    channels: 2,
                    frame_count: 2,
                    audio_offset: 44,
                    audio_bytes: 834,
                    trailing_tag_bytes: 0
                }
        );
    }
    #[test]
    fn rejects_extension_only_random_truncated_or_mixed_frame_claims() {
        let mut mixed = frames();
        mixed[419] = 0x94;
        let mut reserved = frames();
        reserved[2] = 0;
        let mut tail = frames();
        tail.push(0);
        for bytes in [
            vec![0; 1000],
            frames()[..800].to_vec(),
            mixed,
            reserved,
            tail,
            b"ID3\x04\x00\x00\x7f\x7f\x7f\x7f".to_vec(),
        ] {
            assert!(inspect(&mut Cursor::new(&bytes), bytes.len() as u64).is_err());
        }
    }
    #[test]
    fn reports_mpeg_version_and_layer_without_exposing_audio_bytes() {
        let mut bytes = frames();
        bytes[..2].copy_from_slice(&[0xff, 0xfd]); // MPEG-1 Layer II.
        let error = inspect(&mut Cursor::new(&bytes), bytes.len() as u64)
            .unwrap_err()
            .to_string();
        assert!(error.contains("sync=true"));
        assert!(error.contains("version_code=3"));
        assert!(error.contains("layer_code=2"));
        assert!(!error.contains("0xfffd"));
    }
    #[test]
    fn reports_a_bounded_candidate_offset_after_an_unrecognized_prefix() {
        let prefix = [0x11; 12];
        let data = [prefix.as_slice(), frames().as_slice()].concat();
        assert_eq!(
            find_mpeg1_layer3_candidate(&mut Cursor::new(&data), 0, data.len() as u64).unwrap(),
            Some(12)
        );
    }
    #[test]
    fn permits_bounded_opaque_prefix_only_before_verified_frames() {
        let tag = b"ID3\x04\x00\x00\x00\x00\x00\x00";
        let prefix = [0x11u8; 437];
        let bytes = [tag.as_slice(), prefix.as_slice(), frames().as_slice()].concat();
        let codec = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert!(
            codec
                == OtherCodec::Mpeg1Layer3 {
                    sample_rate: 44100,
                    channels: 2,
                    frame_count: 2,
                    audio_offset: 447,
                    audio_bytes: 834,
                    trailing_tag_bytes: 0
                }
        );
        let malformed = [tag.as_slice(), prefix.as_slice(), frames().as_slice(), b"x"].concat();
        assert!(inspect(&mut Cursor::new(&malformed), malformed.len() as u64).is_err());
    }
    #[test]
    fn excludes_only_a_complete_bounded_apev2_trailing_tag() {
        let mut footer = [0u8; 32];
        footer[..8].copy_from_slice(b"APETAGEX");
        footer[8..12].copy_from_slice(&2000u32.to_le_bytes());
        footer[12..16].copy_from_slice(&43u32.to_le_bytes());
        footer[16..20].copy_from_slice(&1u32.to_le_bytes());
        let mut tag = vec![0; 8];
        tag.extend_from_slice(b"AA\0");
        tag.extend_from_slice(&footer);
        let bytes = [frames().as_slice(), tag.as_slice()].concat();
        let codec = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert!(
            codec
                == OtherCodec::Mpeg1Layer3 {
                    sample_rate: 44100,
                    channels: 2,
                    frame_count: 2,
                    audio_offset: 0,
                    audio_bytes: 834,
                    trailing_tag_bytes: 43
                }
        );

        footer[20..24].copy_from_slice(&1u32.to_le_bytes());
        tag.truncate(11);
        tag.extend_from_slice(&footer);
        let malformed = [frames().as_slice(), tag.as_slice()].concat();
        assert!(inspect(&mut Cursor::new(&malformed), malformed.len() as u64).is_err());
    }
    #[test]
    fn preserves_bounded_opaque_bytes_after_a_complete_apev2_tag() {
        let mut item = vec![0; 8];
        item.extend_from_slice(b"AA\0");
        let tag_bytes = u32::try_from(item.len() + 32).unwrap();
        let mut header = [0u8; 32];
        header[..8].copy_from_slice(b"APETAGEX");
        header[8..12].copy_from_slice(&2000u32.to_le_bytes());
        header[12..16].copy_from_slice(&tag_bytes.to_le_bytes());
        header[16..20].copy_from_slice(&1u32.to_le_bytes());
        header[20..24].copy_from_slice(&0xa000_0000u32.to_le_bytes());
        let mut footer = header;
        footer[20..24].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        let opaque_tail = [0x5au8; 13];
        let bytes = [
            frames().as_slice(),
            header.as_slice(),
            item.as_slice(),
            footer.as_slice(),
            opaque_tail.as_slice(),
        ]
        .concat();
        let codec = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert!(
            codec
                == OtherCodec::Mpeg1Layer3 {
                    sample_rate: 44100,
                    channels: 2,
                    frame_count: 2,
                    audio_offset: 0,
                    audio_bytes: 834,
                    trailing_tag_bytes: 88
                }
        );
    }
    #[test]
    fn classifies_only_known_container_signatures() {
        let ape = b"APETAGEX";
        assert_eq!(
            classify_prefix(&mut Cursor::new(ape), 0, ape.len() as u64).unwrap(),
            "apev2"
        );
        let unknown = b"private bytes";
        assert_eq!(
            classify_prefix(&mut Cursor::new(unknown), 0, unknown.len() as u64).unwrap(),
            "unrecognized"
        );
    }
}
