//! 现代化渲染底座（阶段 A POC）：DirectComposition 视觉树 + D3D11 纹理 + DWM 系统亚克力。
//!
//! 取代分层窗口的 `UpdateLayeredWindow`：
//! - 窗口样式用 `WS_EX_NOREDIRECTIONBITMAP`（不再用 `WS_EX_LAYERED`）；
//! - 每个窗口建 DirectComposition 视觉树：Device → Target → Visual，
//!   Visual 的内容是 `IDCompositionSurface`（`SetContent` 只接受
//!   IDCompositionSurface / IDXGISwapChain1 / CreateSurfaceFromHandle 包装对象，
//!   **不接受裸 D3D11 纹理**——阶段 A 首版就是栽在这里，E_INVALIDARG）；
//! - 每帧 `surface.BeginDraw(IDXGISurface)` → 拿 D3D11 纹理 → `Map(WRITE_DISCARD)`
//!   写入预乘 BGRA → `Unmap` → `EndDraw` → `Commit`。内容与旧 `render::present`
//!   同源，**egui 绘制层零改动**；
//! - `DXGI_ALPHA_MODE_PREMULTIPLIED` 语义保留逐像素透明与圆角；
//! - 窗口背后叠加 `DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW`（亚克力），
//!   DWM 实时模糊窗口背后的任意内容，突破分层窗口"拿不到背后像素"的限制。
//!
//! 用法：
//! ```ignore
//! let layer = DcompLayer::attach(hwnd)?;   // 建视觉树 + 亚克力（一次）
//! layer.present(&bgra, w, h)?;              // 每帧贴内容（尺寸变了自动重建 surface）
//! ```

use windows::core::{Interface, IUnknown};
use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_MAPPED_SUBRESOURCE, ID3D11Device, ID3D11DeviceContext,
    ID3D11Texture2D, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_WRITE_DISCARD,
    D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionSurface, IDCompositionTarget,
    IDCompositionVisual,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};

/// 一个窗口的 DirectComposition 合成层。窗口销毁时随所属结构一起 drop。
pub struct DcompLayer {
    /// 持有 D3D device 保活（DComp device 从它的 DXGI device 创建）
    _d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    /// 承载内容的 surface（尺寸变化时重建）
    surface: IDCompositionSurface,
    visual: IDCompositionVisual,
    /// 根视觉树宿主，按窗口持有
    _target: IDCompositionTarget,
    dcomp: IDCompositionDevice,
    w: u32,
    h: u32,
}

/// 给失败点打标签，避免只看到"参数错误"却不知道是哪一步。
macro_rules! step {
    ($label:literal, $expr:expr) => {
        match $expr {
            Ok(v) => v,
            Err(e) => {
                crate::tlog!("[dcomp] {} 失败: {:?}", $label, e);
                return Err(e);
            }
        }
    };
}

impl DcompLayer {
    /// 给窗口挂上 DirectComposition 视觉树 + DWM 亚克力。
    /// 调用前窗口必须以 `WS_EX_NOREDIRECTIONBITMAP` 创建。
    pub fn attach(hwnd: HWND, w: u32, h: u32) -> windows::core::Result<Self> {
        unsafe {
            // 1) D3D11 设备（BGRA 支持是 DirectComposition 的硬性要求）
            let mut device: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            step!(
                "D3D11CreateDevice",
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )
            );
            let d3d = device.ok_or_else(no_device)?;
            let ctx = ctx.ok_or_else(no_device)?;

            // 2) D3D device → DXGI device → DirectComposition device
            let dxgi: IDXGIDevice = step!("d3d→IDXGIDevice", d3d.cast());
            let dcomp: IDCompositionDevice =
                step!("DCompositionCreateDevice", DCompositionCreateDevice(&dxgi));

            // 3) 目标(窗口) → 视觉 → surface 内容
            //    topmost=true：NCRB 窗口没有重定向位图，视觉树必须放最上层
            let target = step!(
                "CreateTargetForHwnd",
                dcomp.CreateTargetForHwnd(hwnd, true)
            );
            let visual = step!("CreateVisual", dcomp.CreateVisual());
            let (w, h) = (w.max(1), h.max(1));
            let surface = step!(
                "CreateSurface",
                dcomp.CreateSurface(
                    w,
                    h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )
            );
            step!(
                "SetContent",
                visual.SetContent(Some(&surface as &IUnknown))
            );
            step!("SetRoot", target.SetRoot(&visual));
            step!("Commit(attach)", dcomp.Commit());

            // 4) DWM 亚克力背景（真模糊，由 DWM 合成）
            let backdrop = DWMSBT_TRANSIENTWINDOW.0 as i32;
            if let Err(e) = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const i32 as *const core::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            ) {
                crate::tlog!("[dcomp] DwmSetWindowAttribute 失败（不影响显示）: {:?}", e);
            }

            Ok(Self {
                _d3d: d3d,
                ctx,
                surface,
                visual,
                _target: target,
                dcomp,
                w,
                h,
            })
        }
    }

    /// 尺寸变化时重建 surface（DirectComposition 内容尺寸固定）。
    pub fn resize(&mut self, w: u32, h: u32) -> windows::core::Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if w == self.w && h == self.h {
            return Ok(());
        }
        unsafe {
            let surface = step!(
                "CreateSurface(resize)",
                self.dcomp.CreateSurface(
                    w,
                    h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )
            );
            step!(
                "SetContent(resize)",
                self.visual.SetContent(Some(&surface as &IUnknown))
            );
            step!("Commit(resize)", self.dcomp.Commit());
            self.surface = surface;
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
            // windows 0.58 提供泛型 BeginDraw<T>：直接请求 IDXGISurface
            let mut offset = POINT::default();
            let surf: IDXGISurface = step!(
                "BeginDraw",
                self.surface.BeginDraw::<IDXGISurface>(None, &mut offset)
            );
            // DComp 创建的 surface 内部就是 D3D11 纹理，可 cast 到 ID3D11Texture2D
            let tex: ID3D11Texture2D = step!("surface→纹理", surf.cast());

            let mut mapped: D3D11_MAPPED_SUBRESOURCE = std::mem::zeroed();
            step!(
                "Map",
                self.ctx
                    .Map(&tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
            );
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
            self.ctx.Unmap(&tex, 0);
            step!("EndDraw", self.surface.EndDraw());
            step!("Commit(present)", self.dcomp.Commit());
        }
        Ok(())
    }
}

fn no_device() -> windows::core::Error {
    windows::core::Error::from(windows::core::HRESULT::from_win32(1))
}
