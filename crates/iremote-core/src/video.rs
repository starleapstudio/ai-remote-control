//! Video fragment wire format (Issue #3).

/// Max plaintext size of one video fragment (header + payload), before E2E seal.
pub const MAX_VIDEO_FRAG_PLAINTEXT: usize = 1200;
/// Fixed header size for version 1.
pub const VIDEO_FRAG_HEADER_LEN: usize = 18;
/// Max Annex-B payload bytes in one fragment.
pub const MAX_VIDEO_FRAG_PAYLOAD: usize = MAX_VIDEO_FRAG_PLAINTEXT - VIDEO_FRAG_HEADER_LEN;

pub const VIDEO_FRAG_VERSION: u8 = 1;
const FLAG_KEYFRAME: u8 = 0x01;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFragment {
    pub frame_id: u32,
    pub frag_index: u16,
    pub frag_total: u16,
    pub is_keyframe: bool,
    pub timestamp_ms: u64,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoCodecError {
    Truncated,
    BadVersion(u8),
    BadFragTotal,
    PayloadTooLarge,
    IndexOutOfRange,
}

impl std::fmt::Display for VideoCodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated"),
            Self::BadVersion(v) => write!(f, "bad_version:{v}"),
            Self::BadFragTotal => write!(f, "bad_frag_total"),
            Self::PayloadTooLarge => write!(f, "payload_too_large"),
            Self::IndexOutOfRange => write!(f, "index_out_of_range"),
        }
    }
}

impl VideoFragment {
    pub fn encode(&self) -> Result<Vec<u8>, VideoCodecError> {
        if self.frag_total == 0 {
            return Err(VideoCodecError::BadFragTotal);
        }
        if self.frag_index >= self.frag_total {
            return Err(VideoCodecError::IndexOutOfRange);
        }
        if self.payload.len() > MAX_VIDEO_FRAG_PAYLOAD {
            return Err(VideoCodecError::PayloadTooLarge);
        }
        let mut out = Vec::with_capacity(VIDEO_FRAG_HEADER_LEN + self.payload.len());
        out.push(VIDEO_FRAG_VERSION);
        out.push(if self.is_keyframe { FLAG_KEYFRAME } else { 0 });
        out.extend_from_slice(&self.frame_id.to_be_bytes());
        out.extend_from_slice(&self.frag_index.to_be_bytes());
        out.extend_from_slice(&self.frag_total.to_be_bytes());
        out.extend_from_slice(&self.timestamp_ms.to_be_bytes());
        out.extend_from_slice(&self.payload);
        debug_assert!(out.len() <= MAX_VIDEO_FRAG_PLAINTEXT);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, VideoCodecError> {
        if bytes.len() < VIDEO_FRAG_HEADER_LEN {
            return Err(VideoCodecError::Truncated);
        }
        if bytes.len() > MAX_VIDEO_FRAG_PLAINTEXT {
            return Err(VideoCodecError::PayloadTooLarge);
        }
        let version = bytes[0];
        if version != VIDEO_FRAG_VERSION {
            return Err(VideoCodecError::BadVersion(version));
        }
        let flags = bytes[1];
        let frame_id = u32::from_be_bytes(bytes[2..6].try_into().unwrap());
        let frag_index = u16::from_be_bytes(bytes[6..8].try_into().unwrap());
        let frag_total = u16::from_be_bytes(bytes[8..10].try_into().unwrap());
        let timestamp_ms = u64::from_be_bytes(bytes[10..18].try_into().unwrap());
        if frag_total == 0 {
            return Err(VideoCodecError::BadFragTotal);
        }
        if frag_index >= frag_total {
            return Err(VideoCodecError::IndexOutOfRange);
        }
        Ok(Self {
            frame_id,
            frag_index,
            frag_total,
            is_keyframe: flags & FLAG_KEYFRAME != 0,
            timestamp_ms,
            payload: bytes[VIDEO_FRAG_HEADER_LEN..].to_vec(),
        })
    }
}

/// Split an encoded access unit into MTU-safe fragments.
pub fn fragment_access_unit(
    frame_id: u32,
    is_keyframe: bool,
    timestamp_ms: u64,
    bitstream: &[u8],
) -> Result<Vec<VideoFragment>, VideoCodecError> {
    if bitstream.is_empty() {
        return Ok(vec![VideoFragment {
            frame_id,
            frag_index: 0,
            frag_total: 1,
            is_keyframe,
            timestamp_ms,
            payload: Vec::new(),
        }]);
    }
    let chunks: Vec<&[u8]> = bitstream.chunks(MAX_VIDEO_FRAG_PAYLOAD).collect();
    let frag_total = u16::try_from(chunks.len()).map_err(|_| VideoCodecError::BadFragTotal)?;
    if frag_total == 0 {
        return Err(VideoCodecError::BadFragTotal);
    }
    let mut out = Vec::with_capacity(chunks.len());
    for (i, chunk) in chunks.into_iter().enumerate() {
        out.push(VideoFragment {
            frame_id,
            frag_index: i as u16,
            frag_total,
            is_keyframe,
            timestamp_ms,
            payload: chunk.to_vec(),
        });
    }
    Ok(out)
}

/// Reassemble fragments for a single frame_id. Returns None if incomplete / inconsistent.
pub fn reassemble_frame(frags: &[VideoFragment]) -> Option<Vec<u8>> {
    if frags.is_empty() {
        return None;
    }
    let frame_id = frags[0].frame_id;
    let frag_total = frags[0].frag_total;
    let is_keyframe = frags[0].is_keyframe;
    if frag_total as usize != frags.len() {
        return None;
    }
    let mut slots: Vec<Option<&[u8]>> = vec![None; frag_total as usize];
    for f in frags {
        if f.frame_id != frame_id || f.frag_total != frag_total || f.is_keyframe != is_keyframe {
            return None;
        }
        if f.frag_index as usize >= slots.len() {
            return None;
        }
        if slots[f.frag_index as usize].is_some() {
            return None; // duplicate
        }
        slots[f.frag_index as usize] = Some(&f.payload);
    }
    if slots.iter().any(|s| s.is_none()) {
        return None;
    }
    let mut out = Vec::new();
    for s in slots {
        out.extend_from_slice(s.unwrap());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_single_keyframe() {
        let f = VideoFragment {
            frame_id: 42,
            frag_index: 0,
            frag_total: 1,
            is_keyframe: true,
            timestamp_ms: 1733126400100,
            payload: vec![0x00, 0x00, 0x00, 0x01, 0x67],
        };
        let bytes = f.encode().unwrap();
        assert!(bytes.len() <= MAX_VIDEO_FRAG_PLAINTEXT);
        assert_eq!(VideoFragment::decode(&bytes).unwrap(), f);
    }

    #[test]
    fn fragment_boundary_and_reassemble() {
        let big = vec![0xABu8; MAX_VIDEO_FRAG_PAYLOAD + 100];
        let frags = fragment_access_unit(7, false, 1000, &big).unwrap();
        assert_eq!(frags.len(), 2);
        assert_eq!(frags[0].frag_total, 2);
        assert!(!frags[0].is_keyframe);
        assert_eq!(frags[0].payload.len(), MAX_VIDEO_FRAG_PAYLOAD);
        assert_eq!(frags[1].payload.len(), 100);
        for f in &frags {
            let enc = f.encode().unwrap();
            assert!(enc.len() <= MAX_VIDEO_FRAG_PLAINTEXT);
        }
        let back = reassemble_frame(&frags).unwrap();
        assert_eq!(back, big);
    }

    #[test]
    fn missing_frag_drops_frame() {
        let frags =
            fragment_access_unit(1, true, 1, &vec![1u8; MAX_VIDEO_FRAG_PAYLOAD + 1]).unwrap();
        assert_eq!(frags.len(), 2);
        assert!(reassemble_frame(&frags[..1]).is_none());
    }

    #[test]
    fn reject_oversized_payload() {
        let f = VideoFragment {
            frame_id: 1,
            frag_index: 0,
            frag_total: 1,
            is_keyframe: false,
            timestamp_ms: 0,
            payload: vec![0; MAX_VIDEO_FRAG_PAYLOAD + 1],
        };
        assert_eq!(f.encode().unwrap_err(), VideoCodecError::PayloadTooLarge);
    }

    #[test]
    fn contract_vector_fields_match() {
        // Logical vector uses payload_hex; wire omits session_id (bound in E2E AAD).
        let payload = hex_decode("0000000167");
        let f = VideoFragment {
            frame_id: 42,
            frag_index: 0,
            frag_total: 1,
            is_keyframe: true,
            timestamp_ms: 1733126400100,
            payload,
        };
        let dec = VideoFragment::decode(&f.encode().unwrap()).unwrap();
        assert!(dec.is_keyframe);
        assert_eq!(dec.frame_id, 42);
    }

    fn hex_decode(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }
}
