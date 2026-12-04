//! 现代化渲染底座（阶段 A POC）：DirectComposition 视觉树 + D3D11 纹理 + DWM 系统亚克力。
//!
//! 取代分层窗口的 `UpdateLayeredWindow`：
//! - 窗口样式用 `WS_EX_NOREDIRECTIONBITMAP`（不再用 `WS_EX_LAYERED`）；
//! - 每个窗口建 DirectComposition 视觉树：Device → Target → Visual，Visual 的内容
//!   直接设成一张 D3D11 纹理（`IDXGISurface`），纹理建为 DYNAMIC + CPU_WRITE；
//! - 每帧 `Map(WRITE_DISCARD)` 写入预乘 BGRA 再 `Unmap`——内容与旧 `render::present`
//!   同源，**egui 绘制层零改动**；
//! - `DXGI_ALPHA_MODE_PREMULTIPLIED` 语义保留逐像素透明与圆角；
//! - 窗口背后叠加 `DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW`（亚克力），
//!   DWM 实时模糊窗口背后的任意内容，突破分层窗口"拿不到背后像素"的限制。
//!
//! 用法：
//! ```ignore
//! let layer = DcompLayer::attach(hwnd)?;   // 建视觉树 + 亚克力（一次）
//! layer.present(&bgra, w, h)?;              // 每帧贴内容（尺寸变了自动重建纹理）
//! ```
//!
//! 阶段 A 待实机验证的点（见 docs/MODERN-RENDER-PLAN.md 风险登记册）：
//! - `WS_EX_NOACTIVATE` 窗口上亚克力是否退化成纯色（Mica 会，Acrylic 理论上不会）；
//! - `WS_EX_NOREDIRECTIONBITMAP` 与鼠标穿透 hit-test 的组合行为；
//! - Map/Unmap 每帧写入的性能开销。

use windows::core::{Interface, IUnknown};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_WRITE_DISCARD,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DYNAMIC,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;

/// 一个窗口的 DirectComposition 合成层。窗口销毁时随所属结构一起 drop。
pub struct DcompLayer {
    /// 持有 D3D device 保活（DComp device 从它的 DXGI device 创建）
    _d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    /// 承载内容的纹理（尺寸变化时重建）
    tex: ID3D11Texture2D,
    visual: IDCompositionVisual,
    /// 根视觉树宿主，按窗口持有
    _target: IDCompositionTarget,
    dcomp: IDCompositionDevice,
    w: u32,
    h: u32,
}

impl DcompLayer {
    /// 给窗口挂上 DirectComposition 视觉树 + DWM 亚克力。
    /// 调用前窗口必须以 `WS_EX_NOREDIRECTIONBITMAP` 创建。
    pub fn attach(hwnd: HWND, w: u32, h: u32) -> windows::core::Result<Self> {
        unsafe {
            // 1) D3D11 设备（BGRA 支持是 DirectComposition 的硬性要求）
            let mut device: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )?;
            let d3d = device.ok_or_else(no_device)?;
            let ctx = ctx.ok_or_else(no_device)?;

            // 2) D3D device → DXGI device → DirectComposition device
            let dxgi: IDXGIDevice = d3d.cast()?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;

            // 3) 目标(窗口) → 视觉 → 纹理内容
            let target = dcomp.CreateTargetForHwnd(hwnd, false)?;
            let visual = dcomp.CreateVisual()?;
            let w = w.max(1);
            let h = h.max(1);
            let tex = Self::make_texture(&d3d, w, h)?;
            // ID3D11Texture2D 实现了 IDXGISurface；DirectComposition 的 SetContent
            // 接受任意 IUnknown，传纹理本体即可（内部按 IDXGISurface 使用）。
            let content: IUnknown = tex.cast()?;
            visual.SetContent(Some(&content))?;
            target.SetRoot(&visual)?;
            dcomp.Commit()?;

            // 4) DWM 亚克力背景（真模糊，由 DWM 合成）
            let backdrop = DWMSBT_TRANSIENTWINDOW.0 as i32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const i32 as *const core::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );

            Ok(Self {
                _d3d: d3d,
                ctx,
                tex,
                visual,
                _target: target,
                dcomp,
                w,
                h,
            })
        }
    }

    unsafe fn make_texture(
        d3d: &ID3D11Device,
        w: u32,
        h: u32,
    ) -> windows::core::Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        d3d.CreateTexture2D(&desc, None, Some(&mut tex))?;
        tex.ok_or_else(no_device)
    }

    /// 尺寸变化时重建纹理（DirectComposition 内容尺寸固定）。
    pub fn resize(&mut self, w: u32, h: u32) -> windows::core::Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if w == self.w && h == self.h {
            return Ok(());
        }
        unsafe {
            let tex = Self::make_texture(&self._d3d, w, h)?;
            let content: IUnknown = tex.cast()?;
            self.visual.SetContent(Some(&content))?;
            self.dcomp.Commit()?;
            self.tex = tex;
            self.w = w;
            self.h = h;
        }
        Ok(())
    }

    /// 把一帧预乘 BGRA 贴上屏。`bgra` 长度须 >= w*h*4。
    pub fn present(&mut self, bgra: &[u8], w: i32, h: i32) -> windows::core::Result<()> {
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        self.resize(w as u32, h as u32)?;
        unsafe {
            let mut mapped: windows::Win32::Graphics::Direct3D11::D3D11_MAPPED_SUBRESOURCE =
                std::mem::zeroed();
            self.ctx.Map(
                &self.tex,
                0,
                D3D11_MAP_WRITE_DISCARD,
                0,
                Some(&mut mapped),
            )?;
            let dst = mapped.pData as *mut u8;
            if !dst.is_null() {
                let row_bytes = (w as usize) * 4;
                // D3D11 的 RowPitch 可能大于 w*4（对齐），必须逐行拷贝
                for y in 0..h as usize {
                    let src = &bgra[y * row_bytes..(y + 1) * row_bytes];
                    std::ptr::copy_nonoverlapping(
                        src.as_ptr(),
                        dst.add(y * mapped.RowPitch as usize),
                        row_bytes,
                    );
                }
            }
            self.ctx.Unmap(&self.tex, 0);
            self.dcomp.Commit()?;
        }
        Ok(())
    }
}

fn no_device() -> windows::core::Error {
    windows::core::Error::from(windows::core::HRESULT::from_win32(1))
}
