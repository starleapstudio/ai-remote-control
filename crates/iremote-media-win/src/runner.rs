//! Connected-session encode loop: capture → encode → fragment → DataChannel.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use iremote_core::ControlMessage;
use iremote_net::{ChannelType, MediaTransport};

use crate::pipeline::{DynEncodePipeline, EncodePipeline, PipelineStats};
use crate::policy::QualityTier;
use crate::probe::{probe_hw_encoder, MediaError};

/// Open a production pipeline after a successful HW probe.
///
/// - Windows + real HW: DXGI capture + MF hardware encoder
/// - `IREMOTE_MEDIA_WIN_SIMULATE_HW=1`: Mock path for smoke without GPU
/// - Probe failure: [`MediaError::NoHwEncoder`] (never soft-encode)
pub fn open_pipeline_after_probe(tier: QualityTier) -> Result<DynEncodePipeline, MediaError> {
    let info = probe_hw_encoder()?;

    #[cfg(windows)]
    {
        use crate::capture::MockCapture;
        use crate::encoder::{HwEncoder, MockHwEncoder};

        if std::env::var("IREMOTE_MEDIA_WIN_SIMULATE_HW").as_deref() == Ok("1") {
            let mut enc = MockHwEncoder::new();
            enc.configure(tier)?;
            let _ = info;
            return EncodePipeline::new(
                Box::new(MockCapture::new(1280, 720)) as Box<dyn crate::capture::ScreenCapture>,
                Box::new(enc) as Box<dyn HwEncoder>,
                tier,
            );
        }
        let capture = crate::dxgi_capture::DxgiCapture::new(0)?;
        let (w, h) = capture.size();
        let enc = crate::mf_encoder::MfHwEncoder::open(w, h, tier)?;
        let _ = info;
        return EncodePipeline::new(
            Box::new(capture) as Box<dyn crate::capture::ScreenCapture>,
            Box::new(enc) as Box<dyn HwEncoder>,
            tier,
        );
    }

    #[cfg(not(windows))]
    {
        let _ = (info, tier);
        // Unreachable when probe fails on non-Windows; keep type-checkable.
        Err(MediaError::NoHwEncoder)
    }
}

/// Drive the encode loop until `stop` is set. Inbound PLI forces the next IDR.
pub fn run_encode_loop<C, E, T>(
    pipe: &mut EncodePipeline<C, E>,
    transport: &mut T,
    stop: &AtomicBool,
) -> Result<PipelineStats, MediaError>
where
    C: crate::capture::ScreenCapture,
    E: crate::encoder::HwEncoder,
    T: MediaTransport,
{
    while !stop.load(Ordering::SeqCst) {
        while let Some((ct, payload)) = transport
            .try_recv_frame()
            .map_err(MediaError::Sink)?
        {
            if ct == ChannelType::Control {
                if let Ok(ControlMessage::RequestKeyframe { .. }) =
                    ControlMessage::decode(&payload)
                {
                    pipe.request_keyframe();
                }
            }
        }

        pipe.tick(&mut |pkt| {
            transport
                .send_video_packet(pkt)
                .map_err(MediaError::Sink)
        })?;

        thread::sleep(Duration::from_millis(2));
    }
    Ok(pipe.stats().clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use iremote_core::VideoFragment;
    use iremote_net::{CryptoSession, EncryptedPipeChannel, KeyPair, MemoryPipe};
    use std::sync::Arc;

    struct SendOnly(EncryptedPipeChannel);

    impl iremote_net::DataChannel for SendOnly {
        fn send_video_packet(&mut self, data: &[u8]) -> Result<(), String> {
            self.0.send_video_packet(data)
        }
        fn send_input_packet(&mut self, data: &[u8]) -> Result<(), String> {
            self.0.send_input_packet(data)
        }
        fn send_control_packet(&mut self, data: &[u8]) -> Result<(), String> {
            self.0.send_control_packet(data)
        }
        fn close(&mut self, reason: &str) {
            self.0.close(reason);
        }
    }

    impl MediaTransport for SendOnly {
        fn try_recv_frame(&mut self) -> Result<Option<(ChannelType, Vec<u8>)>, String> {
            Ok(None)
        }
    }

    #[test]
    fn mock_pipeline_over_encrypted_pipe() {
        use crate::capture::MockCapture;
        use crate::encoder::MockHwEncoder;

        let mut pipe = EncodePipeline::new(
            MockCapture::new(32, 18),
            MockHwEncoder::new(),
            QualityTier::High,
        )
        .unwrap();

        let a = KeyPair::generate();
        let b = KeyPair::generate();
        let sid = "sess_media_runner";
        let key = a.derive_session_key(&b.public, sid);
        let pipe_mem = Arc::new(MemoryPipe::default());
        let mut tx = SendOnly(EncryptedPipeChannel::new(
            CryptoSession::new(key, sid),
            pipe_mem.clone(),
        ));
        let rx = EncryptedPipeChannel::new(
            CryptoSession::new(b.derive_session_key(&a.public, sid), sid),
            pipe_mem,
        );

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(90));
            stop_flag.store(true, Ordering::SeqCst);
        });

        let stats = run_encode_loop(&mut pipe, &mut tx, &stop).unwrap();
        assert!(stats.frames_out >= 1);
        assert!(stats.keyframes >= 1);
        assert!(stats.bytes_out > 0);

        let mut saw_video = false;
        while let Some((ct, payload)) = rx.recv().unwrap() {
            assert_eq!(ct, ChannelType::Video);
            let _ = VideoFragment::decode(&payload).unwrap();
            saw_video = true;
        }
        assert!(saw_video);
    }

    #[test]
    fn open_after_probe_respects_no_hw() {
        if !crate::probe::platform_supported()
            && std::env::var("IREMOTE_MEDIA_WIN_SIMULATE_HW").as_deref() != Ok("1")
        {
            match open_pipeline_after_probe(QualityTier::Medium) {
                Err(MediaError::NoHwEncoder) => {}
                Ok(_) => panic!("expected no_hw_encoder"),
                Err(e) => panic!("unexpected error: {e}"),
            }
        }
    }
}
