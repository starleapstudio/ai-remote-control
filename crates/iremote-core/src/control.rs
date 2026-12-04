//! Data-plane control messages (PLI / keyframe request).

pub const CONTROL_VERSION: u8 = 1;
pub const CONTROL_MSG_REQUEST_KEYFRAME: u8 = 1;
pub const CONTROL_HEADER_LEN: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlMessage {
    /// Request an IDR / keyframe. `frame_hint == 0` means unknown.
    RequestKeyframe { frame_hint: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlCodecError {
    Truncated,
    BadVersion(u8),
    UnknownType(u8),
}

impl std::fmt::Display for ControlCodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated"),
            Self::BadVersion(v) => write!(f, "bad_version:{v}"),
            Self::UnknownType(t) => write!(f, "unknown_type:{t}"),
        }
    }
}

impl ControlMessage {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::RequestKeyframe { frame_hint } => {
                let mut out = Vec::with_capacity(CONTROL_HEADER_LEN);
                out.push(CONTROL_VERSION);
                out.push(CONTROL_MSG_REQUEST_KEYFRAME);
                out.extend_from_slice(&frame_hint.to_be_bytes());
                out
            }
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ControlCodecError> {
        if bytes.len() < CONTROL_HEADER_LEN {
            return Err(ControlCodecError::Truncated);
        }
        if bytes[0] != CONTROL_VERSION {
            return Err(ControlCodecError::BadVersion(bytes[0]));
        }
        match bytes[1] {
            CONTROL_MSG_REQUEST_KEYFRAME => {
                let frame_hint = u32::from_be_bytes(bytes[2..6].try_into().unwrap());
                Ok(Self::RequestKeyframe { frame_hint })
            }
            other => Err(ControlCodecError::UnknownType(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pli_roundtrip() {
        let m = ControlMessage::RequestKeyframe { frame_hint: 99 };
        let bytes = m.encode();
        assert_eq!(bytes.len(), CONTROL_HEADER_LEN);
        assert_eq!(ControlMessage::decode(&bytes).unwrap(), m);
    }
}
