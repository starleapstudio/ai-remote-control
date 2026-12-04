//! Media Foundation hardware H.264 encoder (Windows only).
//!
//! Never activates a software MFT. Input is CPU BGRA → NV12, output Annex-B.

use std::mem::ManuallyDrop;
use std::ptr;

use windows::core::{Interface, GUID};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaBuffer, IMFMediaEvent, IMFMediaType, IMFSample,
    IMFTransform, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFMediaType_Video, MFStartup, MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
    MFTEnumEx, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
    MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_INFO,
    MFT_REGISTER_TYPE_INFO, MF_E_TRANSFORM_NEED_MORE_INPUT, MF_MT_AVG_BITRATE,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_MT_ALL_SAMPLES_INDEPENDENT, MF_VERSION, MFSTARTUP_NOSOCKET,
};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

use crate::capture::FrameBuffer;
use crate::encoder::{EncodedAu, HwEncoder, HwEncoderInfo};
use crate::policy::QualityTier;
use crate::probe::MediaError;

fn pack_frame_size(w: u32, h: u32) -> u64 {
    ((w as u64) << 32) | (h as u64)
}

fn pack_frame_rate(num: u32, den: u32) -> u64 {
    ((num as u64) << 32) | (den as u64)
}

fn bgra_to_nv12(bgra: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut nv12 = vec![0u8; w * h * 3 / 2];
    // Y plane
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let b = bgra[i] as i32;
            let g = bgra[i + 1] as i32;
            let r = bgra[i + 2] as i32;
            let yv = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            nv12[y * w + x] = yv.clamp(0, 255) as u8;
        }
    }
    // UV plane (4:2:0)
    let uv_off = w * h;
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let mut b_sum = 0i32;
            let mut g_sum = 0i32;
            let mut r_sum = 0i32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let i = ((y + dy) * w + (x + dx)) * 4;
                    b_sum += bgra[i] as i32;
                    g_sum += bgra[i + 1] as i32;
                    r_sum += bgra[i + 2] as i32;
                }
            }
            b_sum /= 4;
            g_sum /= 4;
            r_sum /= 4;
            let u = ((-38 * r_sum - 74 * g_sum + 112 * b_sum + 128) >> 8) + 128;
            let v = ((112 * r_sum - 94 * g_sum - 18 * b_sum + 128) >> 8) + 128;
            let uv_index = uv_off + (y / 2) * w + x;
            nv12[uv_index] = u.clamp(0, 255) as u8;
            nv12[uv_index + 1] = v.clamp(0, 255) as u8;
        }
    }
    nv12
}

/// Convert length-prefixed (AVCC) NAL stream to Annex-B when needed.
fn ensure_annex_b(data: &[u8]) -> Vec<u8> {
    if data.starts_with(&[0, 0, 0, 1]) || data.starts_with(&[0, 0, 1]) {
        return data.to_vec();
    }
    let mut out = Vec::with_capacity(data.len() + 16);
    let mut i = 0usize;
    while i + 4 <= data.len() {
        let len = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        i += 4;
        if i + len > data.len() {
            break;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&data[i..i + len]);
        i += len;
    }
    if out.is_empty() {
        // Fallback: treat whole buffer as one NAL.
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(data);
    }
    out
}

fn bitstream_is_keyframe(annex_b: &[u8]) -> bool {
    let mut i = 0usize;
    while i + 4 < annex_b.len() {
        let start = if annex_b[i..].starts_with(&[0, 0, 0, 1]) {
            i + 4
        } else if annex_b[i..].starts_with(&[0, 0, 1]) {
            i + 3
        } else {
            i += 1;
            continue;
        };
        if start < annex_b.len() {
            let nal_type = annex_b[start] & 0x1f;
            if nal_type == 5 || nal_type == 7 {
                return true;
            }
        }
        i = start;
    }
    false
}

pub fn enum_hw_h264_encoder() -> Result<HwEncoderInfo, MediaError> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
            .map_err(|e| MediaError::Encode(format!("MFStartup: {e}")))?;
    }

    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_NV12,
    };
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };

    let mut activates: *mut Option<IMFActivate> = ptr::null_mut();
    let mut count: u32 = 0;
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&input),
            Some(&output),
            &mut activates,
            &mut count,
        )
    }
    .map_err(|_| MediaError::NoHwEncoder)?;

    if count == 0 || activates.is_null() {
        return Err(MediaError::NoHwEncoder);
    }

    let activate = unsafe { (*activates).clone() };
    unsafe { CoTaskMemFree(Some(activates as *const _)) };

    let activate = activate.ok_or(MediaError::NoHwEncoder)?;
    let mut name_buf = windows::core::PWSTR::null();
    let friendly = unsafe {
        let mut len = 0u32;
        // GetString allocates; use GetAllocatedString if available via attributes.
        let attrs: IMFAttributes = activate.cast().map_err(|_| MediaError::NoHwEncoder)?;
        let _ = attrs;
        name_buf
    };
    let _ = friendly;
    let _ = name_buf;

    Ok(HwEncoderInfo {
        name: "MF Hardware H.264".into(),
        api: "MediaFoundation".into(),
    })
}

pub struct MfHwEncoder {
    info: HwEncoderInfo,
    transform: IMFTransform,
    width: u32,
    height: u32,
    tier: QualityTier,
    stream_started: bool,
}

impl MfHwEncoder {
    pub fn open(width: u32, height: u32, tier: QualityTier) -> Result<Self, MediaError> {
        let info = enum_hw_h264_encoder()?;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .map_err(|e| MediaError::Encode(format!("MFStartup: {e}")))?;
        }

        let input = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_NV12,
        };
        let output = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        };
        let mut activates: *mut Option<IMFActivate> = ptr::null_mut();
        let mut count: u32 = 0;
        unsafe {
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(&input),
                Some(&output),
                &mut activates,
                &mut count,
            )
        }
        .map_err(|_| MediaError::NoHwEncoder)?;
        if count == 0 || activates.is_null() {
            return Err(MediaError::NoHwEncoder);
        }
        let activate = unsafe { (*activates).clone() }
            .ok_or(MediaError::NoHwEncoder)?;
        unsafe { CoTaskMemFree(Some(activates as *const _)) };

        let transform: IMFTransform = unsafe { activate.ActivateObject() }
            .map_err(|e| MediaError::Encode(format!("ActivateObject: {e}")))?;

        let mut enc = Self {
            info,
            transform,
            width,
            height,
            tier,
            stream_started: false,
        };
        enc.configure(tier)?;
        Ok(enc)
    }

    fn set_types(&self) -> Result<(), MediaError> {
        let out_type: IMFMediaType = unsafe { MFCreateMediaType() }
            .map_err(|e| MediaError::Encode(format!("out type: {e}")))?;
        unsafe {
            out_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            out_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            out_type
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_frame_size(self.width, self.height))
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            out_type
                .SetUINT64(
                    &MF_MT_FRAME_RATE,
                    pack_frame_rate(self.tier.fps(), 1),
                )
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            out_type
                .SetUINT32(&MF_MT_AVG_BITRATE, self.tier.bitrate_bps())
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            out_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            out_type
                .SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            self.transform
                .SetOutputType(0, &out_type, 0)
                .map_err(|e| MediaError::Encode(format!("SetOutputType: {e}")))?;
        }

        let in_type: IMFMediaType = unsafe { MFCreateMediaType() }
            .map_err(|e| MediaError::Encode(format!("in type: {e}")))?;
        unsafe {
            in_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            in_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            in_type
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_frame_size(self.width, self.height))
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            in_type
                .SetUINT64(&MF_MT_FRAME_RATE, pack_frame_rate(self.tier.fps(), 1))
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            in_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            self.transform
                .SetInputType(0, &in_type, 0)
                .map_err(|e| MediaError::Encode(format!("SetInputType: {e}")))?;
        }
        Ok(())
    }

    fn ensure_streaming(&mut self) -> Result<(), MediaError> {
        if self.stream_started {
            return Ok(());
        }
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)
                .ok();
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .map_err(|e| MediaError::Encode(format!("BEGIN_STREAMING: {e}")))?;
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(|e| MediaError::Encode(format!("START_OF_STREAM: {e}")))?;
        }
        self.stream_started = true;
        Ok(())
    }

    fn drain_output(&self) -> Result<Option<Vec<u8>>, MediaError> {
        let mut info = MFT_OUTPUT_STREAM_INFO::default();
        unsafe {
            self.transform
                .GetOutputStreamInfo(0, &mut info)
                .map_err(|e| MediaError::Encode(format!("GetOutputStreamInfo: {e}")))?;
        }
        let buf_size = info.cbSize.max(1);
        let buffer: IMFMediaBuffer = unsafe { MFCreateMemoryBuffer(buf_size) }
            .map_err(|e| MediaError::Encode(format!("MFCreateMemoryBuffer: {e}")))?;
        let sample: IMFSample = unsafe { MFCreateSample() }
            .map_err(|e| MediaError::Encode(format!("MFCreateSample: {e}")))?;
        unsafe {
            sample
                .AddBuffer(&buffer)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
        }

        let mut out_buf = MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(Some(sample)),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None::<IMFMediaEvent>),
        };
        let mut status = 0u32;
        let hr = unsafe { self.transform.ProcessOutput(0, &mut [out_buf], &mut status) };
        match hr {
            Ok(()) => {
                let sample = unsafe { out_buf.pSample.as_ref() }
                    .as_ref()
                    .ok_or_else(|| MediaError::Encode("no output sample".into()))?;
                let buffer = unsafe { sample.ConvertToContiguousBuffer() }
                    .map_err(|e| MediaError::Encode(e.to_string()))?;
                let mut data_ptr: *mut u8 = ptr::null_mut();
                let mut max_len = 0u32;
                let mut cur_len = 0u32;
                unsafe {
                    buffer
                        .Lock(&mut data_ptr, Some(&mut max_len), Some(&mut cur_len))
                        .map_err(|e| MediaError::Encode(e.to_string()))?;
                }
                let bytes = unsafe {
                    std::slice::from_raw_parts(data_ptr, cur_len as usize).to_vec()
                };
                unsafe {
                    let _ = buffer.Unlock();
                }
                Ok(Some(bytes))
            }
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(None),
            Err(e) => Err(MediaError::Encode(format!("ProcessOutput: {e}"))),
        }
    }
}

impl HwEncoder for MfHwEncoder {
    fn configure(&mut self, tier: QualityTier) -> Result<(), MediaError> {
        self.tier = tier;
        self.stream_started = false;
        self.set_types()?;
        Ok(())
    }

    fn encode(&mut self, frame: &FrameBuffer, force_idr: bool) -> Result<EncodedAu, MediaError> {
        if frame.width != self.width || frame.height != self.height {
            self.width = frame.width;
            self.height = frame.height;
            self.stream_started = false;
            self.set_types()?;
        }
        self.ensure_streaming()?;

        if force_idr {
            // Best-effort IDR via codec API private data is encoder-specific;
            // many HW MFTs honor flush + restart.
            unsafe {
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            }
            self.stream_started = false;
            self.ensure_streaming()?;
        }

        let nv12 = bgra_to_nv12(&frame.bgra, frame.width, frame.height);
        let buffer: IMFMediaBuffer = unsafe { MFCreateMemoryBuffer(nv12.len() as u32) }
            .map_err(|e| MediaError::Encode(e.to_string()))?;
        unsafe {
            let mut ptr = ptr::null_mut();
            let mut max = 0u32;
            buffer
                .Lock(&mut ptr, Some(&mut max), None)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), ptr, nv12.len());
            buffer.Unlock().map_err(|e| MediaError::Encode(e.to_string()))?;
            buffer
                .SetCurrentLength(nv12.len() as u32)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
        }
        let sample: IMFSample = unsafe { MFCreateSample() }
            .map_err(|e| MediaError::Encode(e.to_string()))?;
        unsafe {
            sample
                .AddBuffer(&buffer)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            sample
                .SetSampleTime((frame.timestamp_ms as i64) * 10_000)
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            sample
                .SetSampleDuration(10_000_000 / i64::from(self.tier.fps().max(1)))
                .map_err(|e| MediaError::Encode(e.to_string()))?;
            self.transform
                .ProcessInput(0, &sample, 0)
                .map_err(|e| MediaError::Encode(format!("ProcessInput: {e}")))?;
        }

        // Drain until we get at least one AU (may need a few pumps on some MFTs).
        for _ in 0..8 {
            if let Some(raw) = self.drain_output()? {
                let bitstream = ensure_annex_b(&raw);
                let is_keyframe = force_idr || bitstream_is_keyframe(&bitstream);
                return Ok(EncodedAu {
                    bitstream,
                    is_keyframe,
                    timestamp_ms: frame.timestamp_ms,
                });
            }
        }
        Err(MediaError::Encode("encoder produced no output".into()))
    }

    fn info(&self) -> &HwEncoderInfo {
        &self.info
    }
}

impl Drop for MfHwEncoder {
    fn drop(&mut self) {
        if self.stream_started {
            unsafe {
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            }
        }
    }
}

// Silence unused import warnings for types kept for API completeness.
#[allow(dead_code)]
fn _keep_guid(_g: GUID) {}
#[allow(dead_code)]
fn _keep_attrs(_: Option<IMFAttributes>) {}
