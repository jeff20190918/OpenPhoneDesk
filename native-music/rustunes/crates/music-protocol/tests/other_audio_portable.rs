use music_protocol::media::other_audio::{OtherCodec, inspect, read_opaque_identity};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Cursor,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(0);

fn frames() -> Vec<u8> {
    let mut frame = vec![0; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0]);
    [frame.clone(), frame].concat()
}

fn temp_file() -> PathBuf {
    let sequence = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "music-protocol-other-audio-{}-{sequence}.bin",
        std::process::id()
    ))
}

#[test]
fn validates_apev2_before_preserving_opaque_tail() {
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
    let tail = [0x5au8; 13];
    let bytes = [
        frames().as_slice(),
        header.as_slice(),
        item.as_slice(),
        footer.as_slice(),
        tail.as_slice(),
    ]
    .concat();

    assert!(matches!(
        inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap(),
        OtherCodec::Mpeg1Layer3 {
            frame_count: 2,
            audio_bytes: 834,
            trailing_tag_bytes: 88,
            ..
        }
    ));

    footer[20..24].copy_from_slice(&1u32.to_le_bytes());
    let malformed = [
        frames().as_slice(),
        header.as_slice(),
        item.as_slice(),
        footer.as_slice(),
        tail.as_slice(),
    ]
    .concat();
    assert!(inspect(&mut Cursor::new(&malformed), malformed.len() as u64).is_err());
}

#[test]
fn hashes_opaque_device_audio_as_the_exact_file_bytes() {
    let path = temp_file();
    let bytes = [0x13u8, 0x57, 0x9b, 0xdf, 0x24, 0x68, 0xac, 0xf0];
    fs::write(&path, bytes).unwrap();
    let result = read_opaque_identity(&path);
    fs::remove_file(&path).unwrap();
    let (size, digest) = result.unwrap();

    assert_eq!(size, bytes.len() as u64);
    assert_eq!(digest, <[u8; 32]>::from(Sha256::digest(bytes)));
}
