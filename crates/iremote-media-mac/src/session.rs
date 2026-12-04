//! Helpers for controller-side video ingest.

use iremote_core::{AssemblerPush, ControlMessage, FragmentAssembler, VideoFragment};

use crate::decode::{DecodeError, DecodedFrame, VideoDecoder};

#[derive(Debug, Default, Clone)]
pub struct ControllerStats {
    pub frames_decoded: u64,
    pub frames_dropped: u64,
    pub pli_sent: u64,
    pub last_frame_id: u32,
    pub last_timestamp_ms: u64,
}

/// Push one decoded video fragment through assembler + decoder.
/// Returns decoded frame and/or a PLI control message to send.
pub fn push_video_fragment<D: VideoDecoder + ?Sized>(
    assembler: &mut FragmentAssembler,
    decoder: &mut D,
    stats: &mut ControllerStats,
    frag: VideoFragment,
) -> Result<(Option<DecodedFrame>, Option<ControlMessage>), DecodeError> {
    let mut pli = None;
    let mut frame = None;
    match assembler.push(frag) {
        AssemblerPush::NeedMore => {}
        AssemblerPush::DroppedIncomplete { frame_id } => {
            stats.frames_dropped += 1;
            stats.pli_sent += 1;
            pli = Some(ControlMessage::RequestKeyframe {
                frame_hint: frame_id,
            });
        }
        AssemblerPush::Complete {
            frame_id,
            is_keyframe,
            timestamp_ms,
            bitstream,
        } => {
            let decoded = decoder.decode(&bitstream, frame_id, timestamp_ms, is_keyframe)?;
            stats.frames_decoded += 1;
            stats.last_frame_id = frame_id;
            stats.last_timestamp_ms = timestamp_ms;
            frame = Some(decoded);
        }
    }
    Ok((frame, pli))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::MockDecoder;
    use iremote_core::fragment_access_unit;

    #[test]
    fn assemble_and_decode_mock_au() {
        let mut asm = FragmentAssembler::new();
        let mut dec = MockDecoder::new(16, 9);
        let mut stats = ControllerStats::default();
        let au = vec![0x00, 0x00, 0x00, 0x01, 0x65, 0xAA, 0xBB];
        let frags = fragment_access_unit(1, true, 50, &au).unwrap();
        let (f, pli) =
            push_video_fragment(&mut asm, &mut dec, &mut stats, frags[0].clone()).unwrap();
        assert!(pli.is_none());
        let f = f.expect("frame");
        assert_eq!(f.frame_id, 1);
        assert_eq!(stats.frames_decoded, 1);
    }
}
