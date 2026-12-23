// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Windows: callback-time D3D11 copy of CEF's pooled shared texture, then
//! the D3D12 open-shared import (delegated to `grafting`).
//!
//! Split out of `native_frame/mod.rs`.

use super::*;

/// Copies callback-scoped CEF D3D11 textures into weld-owned shared textures
/// before opening them on the host's D3D12 device.
pub struct D3d11CallbackFrameCopier {
    device: windows::Win32::Graphics::Direct3D11::ID3D11Device,
    device1: windows::Win32::Graphics::Direct3D11::ID3D11Device1,
    context: windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext4,
    copy_fence: windows::Win32::Graphics::Direct3D11::ID3D11Fence,
    copy_done: std::os::windows::io::OwnedHandle,
    copy_value: std::sync::atomic::AtomicU64,
}

impl D3d11CallbackFrameCopier {
    pub fn new(ctx: &HostWgpuContext) -> Result<Self, ImportError> {
        use windows::{
            Win32::{
                Foundation::HMODULE,
                Graphics::{
                    Direct3D::{
                        D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
                        D3D_FEATURE_LEVEL_11_1,
                    },
                    Direct3D11::{
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FENCE_FLAG_NONE, D3D11_SDK_VERSION,
                        D3D11CreateDevice, ID3D11Device, ID3D11Device1, ID3D11Device5,
                        ID3D11DeviceContext, ID3D11DeviceContext4, ID3D11Fence,
                    },
                    Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4},
                },
                System::Threading::CreateEventW,
            },
            core::Interface,
        };

        if ctx.backend != InteropBackend::Dx12 {
            return Err(ImportError::BackendMismatch {
                frame: NativeFrameKind::Dx12SharedTexture,
                wgpu: ctx.backend,
            });
        }

        let adapter = unsafe {
            let hal_device = ctx.device.as_hal::<wgpu::wgc::api::Dx12>().ok_or(
                ImportError::BackendMismatch {
                    frame: NativeFrameKind::Dx12SharedTexture,
                    wgpu: ctx.backend,
                },
            )?;
            let luid = hal_device.raw_device().GetAdapterLuid();
            let factory = CreateDXGIFactory1::<IDXGIFactory4>()
                .map_err(|err| ImportError::Hal(format!("CreateDXGIFactory1 failed: {err}")))?;
            factory
                .EnumAdapterByLuid::<IDXGIAdapter>(luid)
                .map_err(|err| ImportError::Hal(format!("EnumAdapterByLuid failed: {err}")))?
        };

        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut feature_level = D3D_FEATURE_LEVEL::default();
        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        unsafe {
            D3D11CreateDevice(
                Some(&adapter),
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut feature_level),
                Some(&mut context),
            )
        }
        .map_err(|err| ImportError::Hal(format!("D3D11CreateDevice failed: {err}")))?;
        let device = device
            .ok_or_else(|| ImportError::Hal("D3D11CreateDevice returned no device".into()))?;
        let context = context
            .ok_or_else(|| ImportError::Hal("D3D11CreateDevice returned no context".into()))?;
        let device1 = device
            .cast::<ID3D11Device1>()
            .map_err(|err| ImportError::Hal(format!("ID3D11Device1 cast failed: {err}")))?;

        // D3D11.4 (Windows 10 1703 and later): fence signalled after each copy.
        let context = context
            .cast::<ID3D11DeviceContext4>()
            .map_err(|err| ImportError::Hal(format!("ID3D11DeviceContext4 cast failed: {err}")))?;
        let mut copy_fence: Option<ID3D11Fence> = None;
        // SAFETY: `device` is live and the out pointer is valid for the call.
        unsafe {
            device
                .cast::<ID3D11Device5>()
                .and_then(|device| device.CreateFence(0, D3D11_FENCE_FLAG_NONE, &mut copy_fence))
        }
        .map_err(|err| ImportError::Hal(format!("D3D11 CreateFence failed: {err}")))?;
        let copy_fence =
            copy_fence.ok_or_else(|| ImportError::Hal("D3D11 CreateFence returned null".into()))?;
        // SAFETY: an unnamed auto-reset event; the returned handle is owned here only.
        let copy_done = unsafe {
            use std::os::windows::io::FromRawHandle;
            let event = CreateEventW(None, false, false, None)
                .map_err(|err| ImportError::Hal(format!("CreateEventW failed: {err}")))?;
            std::os::windows::io::OwnedHandle::from_raw_handle(event.0)
        };

        Ok(Self {
            device,
            device1,
            context,
            copy_fence,
            copy_done,
            copy_value: std::sync::atomic::AtomicU64::new(0),
        })
    }

    fn copy_to_owned_shared_frame(
        &self,
        frame: Dx12SharedTexture,
    ) -> Result<
        (
            Dx12SharedTexture,
            windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
        ),
        ImportError,
    > {
        use std::os::windows::io::{AsRawHandle, FromRawHandle};
        use windows::{
            Win32::{
                Foundation::{GENERIC_ALL, HANDLE},
                Graphics::{
                    Direct3D11::{
                        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                        D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX, D3D11_RESOURCE_MISC_SHARED_NTHANDLE,
                        D3D11_USAGE_DEFAULT, ID3D11Texture2D,
                    },
                    Dxgi::{IDXGIKeyedMutex, IDXGIResource1},
                },
            },
            core::{Interface, PCWSTR},
        };

        let size = frame.size;
        let format = frame.format;
        let generation = frame.generation;
        let source_handle = frame.into_owned_handle()?;
        let source = unsafe {
            self.device1
                .OpenSharedResource1::<ID3D11Texture2D>(HANDLE(source_handle.as_raw_handle()))
        }
        .map_err(|err| ImportError::D3d11OpenShared(err.to_string()))?;
        let mut desc = Default::default();
        unsafe { source.GetDesc(&mut desc) };
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32;
        desc.CPUAccessFlags = 0;
        desc.MiscFlags = (D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0
            | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0) as u32;

        let mut target = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut target)) }
            .map_err(|err| ImportError::Hal(format!("D3D11 CreateTexture2D failed: {err}")))?;
        let target =
            target.ok_or_else(|| ImportError::Hal("D3D11 CreateTexture2D returned null".into()))?;
        let target_mutex = target
            .cast::<IDXGIKeyedMutex>()
            .map_err(|err| ImportError::Hal(format!("IDXGIKeyedMutex cast failed: {err}")))?;
        unsafe { target_mutex.AcquireSync(0, 500) }.map_err(|err| {
            ImportError::Hal(format!("IDXGIKeyedMutex AcquireSync failed: {err}"))
        })?;
        unsafe {
            self.context.CopyResource(&target, &source);
        }
        let copy_result = self.flush_and_wait_for_gpu();
        let release_result = unsafe { target_mutex.ReleaseSync(0) }
            .map_err(|err| ImportError::Hal(format!("IDXGIKeyedMutex ReleaseSync failed: {err}")));
        copy_result?;
        release_result?;

        let dxgi_resource = target
            .cast::<IDXGIResource1>()
            .map_err(|err| ImportError::Hal(format!("IDXGIResource1 cast failed: {err}")))?;
        let target_handle = unsafe {
            dxgi_resource
                .CreateSharedHandle(None, GENERIC_ALL.0, PCWSTR::null())
                .map_err(|err| ImportError::Hal(format!("DXGI CreateSharedHandle failed: {err}")))?
        };
        let target_handle =
            unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(target_handle.0) };
        Ok((
            Dx12SharedTexture::from_owned_handle(target_handle, size, format, generation)?,
            target,
        ))
    }

    /// Blocks until the GPU finished the copy, so CEF may recycle its pooled source.
    ///
    /// Roves change: a D3D11 fence and an event. The previous event-query loop never waited:
    /// `GetData` answers `S_FALSE` while the copy is pending, which windows-rs maps to `Ok`.
    fn flush_and_wait_for_gpu(&self) -> Result<(), ImportError> {
        use std::os::windows::io::AsRawHandle;
        use std::sync::atomic::Ordering;
        use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::WaitForSingleObject;

        let hal = |what: &str, err: windows::core::Error| {
            ImportError::Hal(format!("D3D11 copy fence {what} failed: {err}"))
        };
        let value = self.copy_value.fetch_add(1, Ordering::Relaxed) + 1;
        let event = HANDLE(self.copy_done.as_raw_handle());
        // SAFETY: the context, fence and event are owned by `self` and outlive the wait.
        let waited = unsafe {
            self.context
                .Signal(&self.copy_fence, value)
                .map_err(|err| hal("Signal", err))?;
            self.context.Flush();
            self.copy_fence
                .SetEventOnCompletion(value, event)
                .map_err(|err| hal("SetEventOnCompletion", err))?;
            WaitForSingleObject(event, 2000)
        };
        if waited == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err(ImportError::Hal(
                "D3D11 GPU copy timed out after 2 seconds".into(),
            ))
        }
    }
}

impl WgpuTextureImporter {
    /// Copy a callback-scoped Windows CEF frame into an application-owned
    /// texture before returning the CEF surface to its pool.
    ///
    /// CEF permits opening the shared handle inside `OnAcceleratedPaint`, but
    /// the opened resource must not escape that callback. Copying through D3D11
    /// matches CEF's native Windows sharing path and keeps the pooled source
    /// inside the callback.
    pub fn copy_dx12_callback_frame_to_owned(
        frame: Dx12SharedTexture,
        copier: &D3d11CallbackFrameCopier,
    ) -> Result<Dx12SharedTexture, ImportError> {
        let (copied_frame, _d3d11_target) = copier.copy_to_owned_shared_frame(frame)?;
        Ok(copied_frame)
    }

    /// Import a callback-owned CEF frame and perform the cache-visible read
    /// that the D3D11-to-D3D12 handoff requires. Consumes the frame by moving
    /// its Win32 handle into Graft's owned shared-resource wrapper.
    pub fn import_owned_dx12_callback_frame(
        frame: Dx12SharedTexture,
        ctx: &HostWgpuContext,
    ) -> Result<ImportedTexture, ImportError> {
        let imported = Self::import_dx12(frame, ctx)?;
        let cache_flush_buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("weld-cef-dx12-cache-flush"),
            size: wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("weld-cef-dx12-cache-flush"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &imported.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &cache_flush_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        // Roves change: no CPU wait. The host samples the texture in a later submission of this
        // same queue, so the GPU already runs this copy first (upstream's reusable path does the
        // same since 0.15.1).
        ctx.queue.submit([encoder.finish()]);
        Ok(imported)
    }

    /// Compatibility path for hosts that want Weld to both copy and import.
    /// New neutral surface-engine hosts call
    /// [`copy_dx12_callback_frame_to_owned`](Self::copy_dx12_callback_frame_to_owned)
    /// in the callback, then import the transferred handle themselves.
    pub fn copy_dx12_callback_frame(
        frame: Dx12SharedTexture,
        ctx: &HostWgpuContext,
        copier: &D3d11CallbackFrameCopier,
    ) -> Result<ImportedTexture, ImportError> {
        let frame = Self::copy_dx12_callback_frame_to_owned(frame, copier)?;
        Self::import_owned_dx12_callback_frame(frame, ctx)
    }
}

/// The Windows half of [`WgpuTextureImporter::import`] for
/// [`NativeFrame::Dx12SharedTexture`] frames.
pub(super) fn import_dx12(
    frame: Dx12SharedTexture,
    ctx: &HostWgpuContext,
) -> Result<ImportedTexture, ImportError> {
    let frame_size = frame.size();
    if frame_size.width == 0 || frame_size.height == 0 {
        return Err(ImportError::InvalidFrame(
            "D3D shared texture has zero size",
        ));
    }
    if ctx.backend != InteropBackend::Dx12 {
        return Err(ImportError::BackendMismatch {
            frame: NativeFrameKind::Dx12SharedTexture,
            wgpu: ctx.backend,
        });
    }

    // Delegate the generic OpenSharedHandle -> wgpu import to grafting (the
    // shared interop core). welding's CEF-specific callback copy + cache-flush
    // stay in `copy_dx12_callback_frame`, which calls this on the copied,
    // owned shared handle.
    let frame_format = frame.format();
    let frame_generation = frame.generation();
    let owned_handle = frame.into_owned_handle()?;
    let g_host = grafting::HostWgpuContext::new(ctx.device.clone(), ctx.queue.clone());
    let g_resource = grafting::Dx12SharedResource::from_owned_handle(owned_handle);
    let g_frame = grafting::Dx12SharedTexture::new(
        grafting::FrameMetadata {
            size: frame_size,
            format: frame_format,
            generation: frame_generation,
            // The frame has already passed through the D3D11 keyed mutex and
            // GPU copy wait before it reaches this import boundary.
            producer_sync: grafting::SyncMechanism::None,
        },
        g_resource,
        // No external DX12 fence is currently exposed by the CEF copy path.
        0,
    );
    let texture = grafting::import_dx12_shared_texture(g_frame, &g_host)
        .map_err(|err| ImportError::D3d12OpenShared(err.to_string()))?;

    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Ok(ImportedTexture {
        texture,
        view,
        size: wgpu::Extent3d {
            width: frame_size.width,
            height: frame_size.height,
            depth_or_array_layers: 1,
        },
        format: frame_format,
        generation: frame_generation,
    })
}
