//! Annex-B NAL helpers shared by Mock / VideoToolbox paths.

pub fn split_annex_b(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0usize;
    while i + 3 <= data.len() {
        if data[i..].starts_with(&[0, 0, 0, 1]) {
            starts.push(i + 4);
            i += 4;
        } else if data[i..].starts_with(&[0, 0, 1]) {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut nals = Vec::new();
    for (idx, start) in starts.iter().enumerate() {
        let end = starts.get(idx + 1).copied().unwrap_or(data.len());
        // end points to next NAL payload start; find preceding start code length
        let mut real_end = end;
        if idx + 1 < starts.len() {
            // back up over the next start code
            let next_payload = starts[idx + 1];
            if next_payload >= 4 && data[next_payload - 4..next_payload].starts_with(&[0, 0, 0, 1])
            {
                real_end = next_payload - 4;
            } else if next_payload >= 3
                && data[next_payload - 3..next_payload].starts_with(&[0, 0, 1])
            {
                real_end = next_payload - 3;
            }
        }
        if real_end > *start {
            nals.push(&data[*start..real_end]);
        }
    }
    nals
}

pub fn to_avcc(nals: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for nal in nals {
        let len = nal.len() as u32;
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(nal);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_two_nals() {
        let data = [0, 0, 0, 1, 0x67, 0x42, 0x00, 0, 0, 0, 1, 0x68, 0xce];
        let nals = split_annex_b(&data);
        assert_eq!(nals.len(), 2);
        assert_eq!(nals[0], &[0x67, 0x42, 0x00]);
        assert_eq!(nals[1], &[0x68, 0xce]);
    }

    #[test]
    fn annex_b_roundtrip_via_avcc() {
        let nals: [&[u8]; 2] = [&[0x67, 0x42], &[0x65, 0x88, 0x99]];
        let avcc = to_avcc(&nals);
        assert_eq!(&avcc[..4], &2u32.to_be_bytes());
        assert_eq!(&avcc[4..6], nals[0]);
        assert_eq!(&avcc[6..10], &3u32.to_be_bytes());
        assert_eq!(&avcc[10..], nals[1]);
    }
}
