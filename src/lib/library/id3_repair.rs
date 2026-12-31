pub const TAG_HEADER: usize = 10;
const FRAME_HEADER: usize = 10;
const CREDITS_FRAME: &[u8] = b"IPLS";
const HARMLESS_WHEN_EMPTY: &[u8] = b"TENC";

/// The length of the ID3v2 tag that starts with this header.
pub fn tag_length(header: &[u8]) -> usize {
    let content = header[6..TAG_HEADER]
        .iter()
        .fold(0, |size, &byte| size << 7 | usize::from(byte & 0x7f));
    TAG_HEADER + content
}

/// Some taggers write a credits frame holding only its encoding byte, which makes lofty reject the whole tag.
pub fn neutralize_empty_credits(file: &mut [u8]) -> bool {
    if !file.starts_with(b"ID3\x03") || file.len() < TAG_HEADER {
        return false;
    }
    let tag_end = tag_length(file).min(file.len());
    let mut repaired = false;
    let mut offset = TAG_HEADER;
    while offset + FRAME_HEADER <= tag_end && file[offset] != 0 {
        let header = &mut file[offset..offset + FRAME_HEADER];
        let content_size = header[4..8]
            .iter()
            .fold(0, |size, &byte| size << 8 | usize::from(byte));
        if header.starts_with(CREDITS_FRAME) && content_size <= 1 {
            header[..4].copy_from_slice(HARMLESS_WHEN_EMPTY);
            repaired = true;
        }
        offset += FRAME_HEADER + content_size;
    }
    repaired
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: &[u8; 4], content: &[u8]) -> Vec<u8> {
        [
            id,
            &(content.len() as u32).to_be_bytes()[..],
            &[0, 0],
            content,
        ]
        .concat()
    }

    fn tagged(frames: &[Vec<u8>]) -> Vec<u8> {
        let frames = frames.concat();
        let mut file = b"ID3\x03\x00\x00\x00\x00\x00".to_vec();
        file.push(frames.len() as u8);
        file.extend(frames);
        file.extend(b"IPLS audio data");
        file
    }

    #[test]
    fn only_empty_credits_frames_are_neutralized() {
        let mut broken = tagged(&[frame(b"IPLS", b"\x01"), frame(b"TIT2", b"\x00Title")]);
        assert!(neutralize_empty_credits(&mut broken));
        assert_eq!(
            broken,
            tagged(&[frame(b"TENC", b"\x01"), frame(b"TIT2", b"\x00Title")])
        );

        let mut healthy = tagged(&[frame(b"IPLS", b"\x00producer\x00Someone\x00")]);
        assert!(!neutralize_empty_credits(&mut healthy));
        assert!(!neutralize_empty_credits(&mut b"ID3\x03".to_vec()));
    }
}
