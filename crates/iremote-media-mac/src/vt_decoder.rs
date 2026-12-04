//! VideoToolbox H.264 decoder (macOS).

#![cfg(target_os = "macos")]

use std::ffi::c_void;
use std::ptr;
use std::sync::Mutex;

use crate::annexb::{split_annex_b, to_avcc};
use crate::decode::{DecodeError, DecodedFrame, VideoDecoder};

type OSStatus = i32;
type CFTypeRef = *const c_void;
type CFAllocatorRef = *const c_void;
type CMFormatDescriptionRef = *mut c_void;
type CMBlockBufferRef = *mut c_void;
type CMSampleBufferRef = *mut c_void;
type CVImageBufferRef = *mut c_void;
type CVPixelBufferRef = *mut c_void;
type VTDecompressionSessionRef = *mut c_void;
type CFDictionaryRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CmTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

#[allow(clippy::duplicated_attributes)]
#[link(name = "VideoToolbox", kind = "framework")]
#[link(name = "CoreMedia", kind = "framework")]
#[link(name = "CoreVideo", kind = "framework")]
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CMVideoFormatDescriptionCreateFromH264ParameterSets(
        allocator: CFAllocatorRef,
        parameter_set_count: usize,
        parameter_set_pointers: *const *const u8,
        parameter_set_sizes: *const usize,
        nal_unit_header_length: i32,
        format_description_out: *mut CMFormatDescriptionRef,
    ) -> OSStatus;

    fn CMBlockBufferCreateWithMemoryBlock(
        structure_allocator: CFAllocatorRef,
        memory_block: *mut c_void,
        block_length: usize,
        block_allocator: CFAllocatorRef,
        custom_block_source: *const c_void,
        offset_to_data: usize,
        data_length: usize,
        flags: u32,
        block_buffer_out: *mut CMBlockBufferRef,
    ) -> OSStatus;

    fn CMSampleBufferCreateReady(
        allocator: CFAllocatorRef,
        data_buffer: CMBlockBufferRef,
        format_description: CMFormatDescriptionRef,
        num_samples: i64,
        num_sample_timing_entries: i64,
        sample_timing_array: *const c_void,
        num_sample_size_entries: i64,
        sample_size_array: *const usize,
        sample_buffer_out: *mut CMSampleBufferRef,
    ) -> OSStatus;

    fn VTDecompressionSessionCreate(
        allocator: CFAllocatorRef,
        video_format_description: CMFormatDescriptionRef,
        video_decoder_specification: CFDictionaryRef,
        destination_image_buffer_attributes: CFDictionaryRef,
        output_callback: *const VtDecompressionOutputCallbackRecord,
        decompression_session_out: *mut VTDecompressionSessionRef,
    ) -> OSStatus;

    fn VTDecompressionSessionDecodeFrame(
        session: VTDecompressionSessionRef,
        sample_buffer: CMSampleBufferRef,
        decode_flags: u32,
        source_frame_ref_con: *mut c_void,
        info_flags_out: *mut u32,
    ) -> OSStatus;

    fn VTDecompressionSessionWaitForAsynchronousFrames(
        session: VTDecompressionSessionRef,
    ) -> OSStatus;

    fn VTDecompressionSessionInvalidate(session: VTDecompressionSessionRef);
    fn CFRelease(cf: CFTypeRef);

    fn CVPixelBufferGetWidth(pixel_buffer: CVPixelBufferRef) -> usize;
    fn CVPixelBufferGetHeight(pixel_buffer: CVPixelBufferRef) -> usize;
    fn CVPixelBufferLockBaseAddress(pixel_buffer: CVPixelBufferRef, lock_flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(pixel_buffer: CVPixelBufferRef, lock_flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddressOfPlane(
        pixel_buffer: CVPixelBufferRef,
        plane: usize,
    ) -> *mut c_void;
    fn CVPixelBufferGetBytesPerRowOfPlane(pixel_buffer: CVPixelBufferRef, plane: usize) -> usize;
    fn CVPixelBufferGetPixelFormatType(pixel_buffer: CVPixelBufferRef) -> u32;
}

#[repr(C)]
struct VtDecompressionOutputCallbackRecord {
    decompression_output_callback: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *mut c_void,
            OSStatus,
            u32,
            CVImageBufferRef,
            CmTime,
            CmTime,
        ),
    >,
    decompression_output_ref_con: *mut c_void,
}

const PIXEL_BGRA: u32 = 0x4247_5241; // 'BGRA'

struct CallbackState {
    frames: Mutex<Vec<(u32, u32, Vec<u8>)>>,
}

unsafe extern "C" fn decompression_callback(
    decompression_output_ref_con: *mut c_void,
    _source_frame_ref_con: *mut c_void,
    status: OSStatus,
    _info_flags: u32,
    image_buffer: CVImageBufferRef,
    _pts: CmTime,
    _duration: CmTime,
) {
    if status != 0 || image_buffer.is_null() || decompression_output_ref_con.is_null() {
        return;
    }
    let state = &*(decompression_output_ref_con as *const CallbackState);
    let pb = image_buffer as CVPixelBufferRef;
    if CVPixelBufferLockBaseAddress(pb, 0) != 0 {
        return;
    }
    let width = CVPixelBufferGetWidth(pb) as u32;
    let height = CVPixelBufferGetHeight(pb) as u32;
    let fmt = CVPixelBufferGetPixelFormatType(pb);
    let mut rgba = vec![0u8; (width * height * 4) as usize];

    if fmt == PIXEL_BGRA {
        let base = CVPixelBufferGetBaseAddressOfPlane(pb, 0) as *const u8;
        let stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 0);
        for y in 0..height as usize {
            let src = std::slice::from_raw_parts(base.add(y * stride), (width * 4) as usize);
            let dst = &mut rgba[y * width as usize * 4..][..width as usize * 4];
            for x in 0..width as usize {
                dst[x * 4] = src[x * 4 + 2];
                dst[x * 4 + 1] = src[x * 4 + 1];
                dst[x * 4 + 2] = src[x * 4];
                dst[x * 4 + 3] = src[x * 4 + 3];
            }
        }
    } else {
        let y_base = CVPixelBufferGetBaseAddressOfPlane(pb, 0) as *const u8;
        let y_stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 0);
        let uv_base = CVPixelBufferGetBaseAddressOfPlane(pb, 1) as *const u8;
        let uv_stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 1);
        for y in 0..height as usize {
            for x in 0..width as usize {
                let yv = *y_base.add(y * y_stride + x) as i32;
                let uv_index = (y / 2) * uv_stride + (x & !1);
                let u = *uv_base.add(uv_index) as i32 - 128;
                let v = *uv_base.add(uv_index + 1) as i32 - 128;
                let c = yv - 16;
                let r = ((298 * c + 409 * v + 128) >> 8).clamp(0, 255) as u8;
                let g = ((298 * c - 100 * u - 208 * v + 128) >> 8).clamp(0, 255) as u8;
                let b = ((298 * c + 516 * u + 128) >> 8).clamp(0, 255) as u8;
                let i = (y * width as usize + x) * 4;
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                rgba[i + 3] = 255;
            }
        }
    }

    let _ = CVPixelBufferUnlockBaseAddress(pb, 0);
    if let Ok(mut g) = state.frames.lock() {
        g.push((width, height, rgba));
    }
}

pub struct VtDecoder {
    session: VTDecompressionSessionRef,
    format: CMFormatDescriptionRef,
    callback_state: Box<CallbackState>,
    sps: Vec<u8>,
    pps: Vec<u8>,
}

impl VtDecoder {
    pub fn new() -> Result<Self, DecodeError> {
        Ok(Self {
            session: ptr::null_mut(),
            format: ptr::null_mut(),
            callback_state: Box::new(CallbackState {
                frames: Mutex::new(Vec::new()),
            }),
            sps: Vec::new(),
            pps: Vec::new(),
        })
    }

    fn ensure_session(&mut self) -> Result<(), DecodeError> {
        if !self.session.is_null() {
            return Ok(());
        }
        if self.sps.is_empty() || self.pps.is_empty() {
            return Err(DecodeError::Failed("waiting for SPS/PPS".into()));
        }
        unsafe {
            let sets = [self.sps.as_ptr(), self.pps.as_ptr()];
            let sizes = [self.sps.len(), self.pps.len()];
            let mut format: CMFormatDescriptionRef = ptr::null_mut();
            let st = CMVideoFormatDescriptionCreateFromH264ParameterSets(
                ptr::null(),
                2,
                sets.as_ptr(),
                sizes.as_ptr(),
                4,
                &mut format,
            );
            if st != 0 || format.is_null() {
                return Err(DecodeError::Failed(format!("format desc status={st}")));
            }

            let state_ptr = self.callback_state.as_ref() as *const CallbackState as *mut c_void;
            let callback = VtDecompressionOutputCallbackRecord {
                decompression_output_callback: Some(decompression_callback),
                decompression_output_ref_con: state_ptr,
            };
            let mut session: VTDecompressionSessionRef = ptr::null_mut();
            let st = VTDecompressionSessionCreate(
                ptr::null(),
                format,
                ptr::null(),
                ptr::null(),
                &callback,
                &mut session,
            );
            if st != 0 || session.is_null() {
                CFRelease(format as CFTypeRef);
                return Err(DecodeError::Failed(format!("VT session status={st}")));
            }
            self.format = format;
            self.session = session;
        }
        Ok(())
    }
}

impl VideoDecoder for VtDecoder {
    fn decode(
        &mut self,
        bitstream: &[u8],
        frame_id: u32,
        timestamp_ms: u64,
        is_keyframe: bool,
    ) -> Result<DecodedFrame, DecodeError> {
        let nals = split_annex_b(bitstream);
        for nal in &nals {
            if nal.is_empty() {
                continue;
            }
            match nal[0] & 0x1f {
                7 => self.sps = nal.to_vec(),
                8 => self.pps = nal.to_vec(),
                _ => {}
            }
        }
        self.ensure_session()?;

        let non_param: Vec<&[u8]> = nals
            .iter()
            .copied()
            .filter(|n| !n.is_empty() && !matches!(n[0] & 0x1f, 7 | 8))
            .collect();
        if non_param.is_empty() {
            return Err(DecodeError::Failed("AU has only parameter sets".into()));
        }
        let mut avcc = to_avcc(&non_param);

        unsafe {
            let len = avcc.len();
            let mut block: CMBlockBufferRef = ptr::null_mut();
            let st = CMBlockBufferCreateWithMemoryBlock(
                ptr::null(),
                avcc.as_mut_ptr() as *mut c_void,
                len,
                ptr::null(), // caller-owned
                ptr::null(),
                0,
                len,
                0,
                &mut block,
            );
            if st != 0 || block.is_null() {
                return Err(DecodeError::Failed(format!("block buffer {st}")));
            }

            let mut sample: CMSampleBufferRef = ptr::null_mut();
            let sample_size = len;
            let st = CMSampleBufferCreateReady(
                ptr::null(),
                block,
                self.format,
                1,
                0,
                ptr::null(),
                1,
                &sample_size,
                &mut sample,
            );
            if st != 0 || sample.is_null() {
                CFRelease(block as CFTypeRef);
                return Err(DecodeError::Failed(format!("sample buffer {st}")));
            }

            self.callback_state.frames.lock().unwrap().clear();
            let mut flags = 0u32;
            let st = VTDecompressionSessionDecodeFrame(
                self.session,
                sample,
                0,
                ptr::null_mut(),
                &mut flags,
            );
            let _ = VTDecompressionSessionWaitForAsynchronousFrames(self.session);
            CFRelease(sample as CFTypeRef);
            // sample retains block; releasing sample is enough if CreateReady retained it.
            // Also release block to balance our Create.
            CFRelease(block as CFTypeRef);
            // Keep avcc alive until after decode/wait:
            let _keep = &avcc;

            if st != 0 {
                return Err(DecodeError::Failed(format!("decode frame {st}")));
            }
        }

        let (width, height, rgba) = self
            .callback_state
            .frames
            .lock()
            .unwrap()
            .pop()
            .ok_or_else(|| DecodeError::Failed("no decoded frame".into()))?;

        Ok(DecodedFrame {
            width,
            height,
            rgba,
            frame_id,
            timestamp_ms,
            is_keyframe,
        })
    }
}

impl Drop for VtDecoder {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                VTDecompressionSessionInvalidate(self.session);
                CFRelease(self.session as CFTypeRef);
                self.session = ptr::null_mut();
            }
            if !self.format.is_null() {
                CFRelease(self.format as CFTypeRef);
                self.format = ptr::null_mut();
            }
        }
    }
}

unsafe impl Send for VtDecoder {}
