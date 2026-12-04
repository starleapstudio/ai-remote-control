//! DXGI Desktop Duplication capture (Windows only).

use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::Interface;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::capture::{FrameBuffer, ScreenCapture};
use crate::probe::MediaError;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct DxgiCapture {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    staging: ID3D11Texture2D,
    width: u32,
    height: u32,
    last: Option<FrameBuffer>,
}

// DXGI/D3D COM objects are used from a single capture/encode worker thread.
unsafe impl Send for DxgiCapture {}

impl DxgiCapture {
    pub fn new(output_index: u32) -> Result<Self, MediaError> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }

        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let feature_levels = [D3D_FEATURE_LEVEL_11_0];
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(|e| MediaError::Capture(format!("D3D11CreateDevice: {e}")))?;

        let device = device.ok_or_else(|| MediaError::Capture("no d3d device".into()))?;
        let context = context.ok_or_else(|| MediaError::Capture("no d3d context".into()))?;

        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }
            .map_err(|e| MediaError::Capture(format!("DXGI factory: {e}")))?;
        let adapter = unsafe { factory.EnumAdapters1(0) }
            .map_err(|e| MediaError::Capture(format!("EnumAdapters1: {e}")))?;
        let output = unsafe { adapter.EnumOutputs(output_index) }
            .map_err(|e| MediaError::Capture(format!("EnumOutputs({output_index}): {e}")))?;
        let output1: IDXGIOutput1 = output
            .cast()
            .map_err(|e| MediaError::Capture(format!("IDXGIOutput1: {e}")))?;
        let duplication = unsafe { output1.DuplicateOutput(&device) }
            .map_err(|e| MediaError::Capture(format!("DuplicateOutput: {e}")))?;

        let desc = unsafe { duplication.GetDesc() };
        let width = desc.ModeDesc.Width;
        let height = desc.ModeDesc.Height;
        if width == 0 || height == 0 {
            return Err(MediaError::Capture("invalid desktop size".into()));
        }

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging)) }
            .map_err(|e| MediaError::Capture(format!("CreateTexture2D staging: {e}")))?;
        let staging = staging.ok_or_else(|| MediaError::Capture("no staging texture".into()))?;

        let _ = HWND::default(); // silence unused import if any
        let _ = DXGI_MODE_ROTATION_IDENTITY;

        Ok(Self {
            device,
            context,
            duplication,
            staging,
            width,
            height,
            last: None,
        })
    }

    fn recreate_duplication(&mut self) -> Result<(), MediaError> {
        // Best-effort: re-open output 0 on access lost.
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }
            .map_err(|e| MediaError::Capture(format!("recreate factory: {e}")))?;
        let adapter = unsafe { factory.EnumAdapters1(0) }
            .map_err(|e| MediaError::Capture(format!("recreate adapter: {e}")))?;
        let output = unsafe { adapter.EnumOutputs(0) }
            .map_err(|e| MediaError::Capture(format!("recreate output: {e}")))?;
        let output1: IDXGIOutput1 = output
            .cast()
            .map_err(|e| MediaError::Capture(format!("recreate output1: {e}")))?;
        self.duplication = unsafe { output1.DuplicateOutput(&self.device) }
            .map_err(|e| MediaError::Capture(format!("recreate DuplicateOutput: {e}")))?;
        Ok(())
    }

    fn map_staging_to_frame(&self) -> Result<FrameBuffer, MediaError> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context.Map(
                Some((&self.staging).into()),
                0,
                D3D11_MAP_READ,
                0,
                Some(&mut mapped),
            )
        }
        .map_err(|e| MediaError::Capture(format!("Map staging: {e}")))?;

        let pitch = mapped.RowPitch as usize;
        let mut bgra = vec![0u8; (self.width * self.height * 4) as usize];
        unsafe {
            let src = mapped.pData as *const u8;
            for y in 0..self.height as usize {
                let row = std::slice::from_raw_parts(src.add(y * pitch), (self.width * 4) as usize);
                let dst_start = y * (self.width as usize) * 4;
                bgra[dst_start..dst_start + row.len()].copy_from_slice(row);
            }
            self.context.Unmap(Some((&self.staging).into()), 0);
        }

        Ok(FrameBuffer {
            width: self.width,
            height: self.height,
            timestamp_ms: now_ms(),
            bgra,
        })
    }
}

impl ScreenCapture for DxgiCapture {
    fn grab(&mut self) -> Result<FrameBuffer, MediaError> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        let acquired = unsafe {
            self.duplication
                .AcquireNextFrame(33, &mut info, &mut resource)
        };
        match acquired {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                return Err(MediaError::CaptureTimeout);
            }
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                let _ = unsafe { self.duplication.ReleaseFrame() };
                self.recreate_duplication()?;
                return Err(MediaError::CaptureTimeout);
            }
            Err(e) => {
                return Err(MediaError::Capture(format!("AcquireNextFrame: {e}")));
            }
        }

        let resource = resource.ok_or_else(|| MediaError::Capture("no desktop resource".into()))?;
        let texture: ID3D11Texture2D = resource
            .cast()
            .map_err(|e| MediaError::Capture(format!("cast texture: {e}")))?;

        unsafe {
            self.context
                .CopyResource(Some((&self.staging).into()), Some((&texture).into()));
        }
        let frame = self.map_staging_to_frame();
        let _ = unsafe { self.duplication.ReleaseFrame() };
        let frame = frame?;
        self.last = Some(frame.clone());
        Ok(frame)
    }

    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}
