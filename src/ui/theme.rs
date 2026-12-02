//! 外观主题：皮肤（Skin）× 明暗（Dark/Light）正交，颜色 token 对齐 `docs/SKIN-PORT-SPEC.md`。
//!
//! 数据模型（与 C# `Theming/ThemeService` 一致）：
//!
//! ```text
//! BASE_DARK / BASE_LIGHT  →  SkinOverride（只写差异）  →  14 套完整 Theme
//! ```
//!
//! 皮肤字典里 `Surface.Dock` / `Surface.Raised` 自带的 alpha **运行时被滑杆覆写**：
//! Dock = ui_alpha，Raised = min(1, ui_alpha + 0.15)，Widget 恒 1.0（见 `config.rs`）。
//! 其余 token 的 alpha 原样采用本文件的值。
//!
//! 颜色一律 `0xAARRGGBB`（与 Win32 ARGB 一致，`render::premul_from_argb` 直读）。
//! 本项目是逐像素 alpha 的分层窗口，拿不到桌面像素，"毛玻璃"靠半透明底 +
//! 内高光（Sheen）+ 细亮边（Border.Dock）+ 投影（Shadow.Dock）模拟。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

// =====================================================================
//  皮肤枚举
// =====================================================================

/// 七套皮肤；Orbit 即基础主题（无覆盖字典），其余六套为覆盖层。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skin {
    Orbit,
    Fluent,
    Translucent,
    Flat,
    Neon,
    Mac,
    Glass,
}

impl Skin {
    pub const ALL: [Skin; 7] = [
        Skin::Orbit,
        Skin::Fluent,
        Skin::Translucent,
        Skin::Flat,
        Skin::Neon,
        Skin::Mac,
        Skin::Glass,
    ];

    /// 设置页显示名
    pub fn name(self) -> &'static str {
        match self {
            Skin::Orbit => "Orbit",
            Skin::Fluent => "Fluent",
            Skin::Translucent => "半透明",
            Skin::Flat => "扁平",
            Skin::Neon => "霓虹",
            Skin::Mac => "macOS",
            Skin::Glass => "玻璃",
        }
    }

    /// 切到该皮肤时自动套到透明度滑杆的值
    pub fn recommended_alpha(self) -> f32 {
        match self {
            Skin::Orbit => 0.80,
            Skin::Fluent => 0.92,
            Skin::Translucent => 0.45,
            Skin::Flat => 1.00,
            Skin::Neon => 0.90,
            Skin::Mac => 0.65,
            Skin::Glass => 0.40,
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "orbit" | "base" | "default" => Some(Skin::Orbit),
            "fluent" => Some(Skin::Fluent),
            "translucent" | "半透明" => Some(Skin::Translucent),
            "flat" | "扁平" => Some(Skin::Flat),
            "neon" | "霓虹" => Some(Skin::Neon),
            "mac" | "macos" => Some(Skin::Mac),
            "glass" | "玻璃" => Some(Skin::Glass),
            _ => None,
        }
    }
}

// =====================================================================
//  Sheen 渐变
// =====================================================================

/// Dock 玻璃高光渐变。`stops` 按 offset 升序（0.0 → 1.0），`len` = 有效 stop 数。
/// 基础主题 3 stop（0 / 0.38 / 1），皮肤覆盖字典 2 stop（0 / 1）。
#[derive(Clone, Copy)]
pub struct Sheen {
    pub stops: [(u32, f32); 3],
    pub len: usize,
}

pub const fn sheen2(a: u32, b: u32) -> Sheen {
    Sheen { stops: [(a, 0.0), (b, 1.0), (0, 1.0)], len: 2 }
}

pub const fn sheen3(a: u32, mid: u32, b: u32) -> Sheen {
    Sheen { stops: [(a, 0.0), (mid, 0.38), (b, 1.0)], len: 3 }
}

/// 在 `t ∈ [0,1]` 处采样渐变（线性插值 RGB + alpha），返回 `0xAARRGGBB`。
pub fn sample_sheen(s: &Sheen, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let mut i = 0;
    while i + 1 < s.len && t > s.stops[i + 1].1 {
        i += 1;
    }
    let (c0, o0) = s.stops[i.min(s.len - 1)];
    let (c1, o1) = s.stops[(i + 1).min(s.len - 1)];
    let span = (o1 - o0).max(1e-6);
    let k = ((t - o0) / span).clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let a = ((c0 >> shift) & 0xFF) as f32;
        let b = ((c1 >> shift) & 0xFF) as f32;
        (a + (b - a) * k).round() as u32
    };
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

// =====================================================================
//  Theme：完整 token 表（14 套，由 base + override 合并生成）
// =====================================================================

#[derive(Clone, Copy)]
pub struct Theme {
    /// 存进 `settings.txt` 的键，形如 `fluent_dark`
    pub key: &'static str,
    /// 设置页显示名
    pub name: &'static str,
    pub skin: Skin,
    /// 是否深色底（决定 egui 的 Dark / Light 视觉）
    pub dark: bool,
    /// 切到这套时滑杆应回显的透明度
    pub recommended_alpha: f32,

    // ---- Surface ----
    /// Dock 底板基色（运行时 alpha = ui_alpha）
    pub surface_dock: u32,
    /// 弹出面板 / 浮层底色（运行时 alpha = min(1, ui_alpha + 0.15)）
    pub surface_raised: u32,
    pub surface_sunken: u32,
    pub surface_hover: u32,
    pub surface_pressed: u32,
    /// 输入框（不参与透明度覆写）
    pub surface_field: u32,
    /// 下拉弹出层（不参与透明度覆写）
    pub surface_popup: u32,
    pub surface_track: u32,
    pub surface_thumb: u32,
    /// 天气挂件底色：RGB = Surface.Dock，alpha 恒 1.0
    pub surface_widget: u32,

    // ---- Text ----
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,

    // ---- Border ----
    pub border_subtle: u32,
    pub border_strong: u32,
    pub border_field: u32,
    /// Dock 玻璃亮边
    pub border_dock: u32,
    pub sheen: Sheen,
    pub shadow_dock: u32,

    // ---- Accent / 语义色 ----
    pub accent: u32,
    pub accent_text: u32,
    pub danger: u32,
    pub success: u32,
    pub warning: u32,

    // ---- 圆角（逻辑点）----
    pub radius_dock: f32,
    pub radius_island: f32,
    pub radius_popup: f32,

    // ---- Rust 独有派生位（C# 规格未定义，见 derive_*）----
    pub icon_dim: u32,
    pub divider: u32,
    pub tip_bg: u32,
    pub tip_text: u32,
    pub pin: u32,
    pub sun: u32,
    pub moon: u32,
    pub rain: u32,
    pub cloud: u32,
}

/// 皮肤覆盖表：只写与基础主题不同的 token，其余 `None` 回落 base。
#[derive(Clone, Copy)]
struct SkinOverride {
    surface_dock: Option<u32>,
    surface_raised: Option<u32>,
    surface_sunken: Option<u32>,
    surface_hover: Option<u32>,
    surface_pressed: Option<u32>,
    surface_field: Option<u32>,
    surface_popup: Option<u32>,
    surface_track: Option<u32>,
    surface_thumb: Option<u32>,
    text_primary: Option<u32>,
    text_secondary: Option<u32>,
    text_muted: Option<u32>,
    border_subtle: Option<u32>,
    border_strong: Option<u32>,
    border_field: Option<u32>,
    border_dock: Option<u32>,
    sheen: Option<Sheen>,
    shadow_dock: Option<u32>,
    accent: Option<u32>,
    accent_text: Option<u32>,
    danger: Option<u32>,
    success: Option<u32>,
    warning: Option<u32>,
    radius_dock: Option<f32>,
    radius_island: Option<f32>,
    radius_popup: Option<f32>,
}

impl SkinOverride {
    const EMPTY: SkinOverride = SkinOverride {
        surface_dock: None,
        surface_raised: None,
        surface_sunken: None,
        surface_hover: None,
        surface_pressed: None,
        surface_field: None,
        surface_popup: None,
        surface_track: None,
        surface_thumb: None,
        text_primary: None,
        text_secondary: None,
        text_muted: None,
        border_subtle: None,
        border_strong: None,
        border_field: None,
        border_dock: None,
        sheen: None,
        shadow_dock: None,
        accent: None,
        accent_text: None,
        danger: None,
        success: None,
        warning: None,
        radius_dock: None,
        radius_island: None,
        radius_popup: None,
    };
}

/// 定义一条皮肤×明暗的覆盖表；字段名必须与 `SkinOverride` 一致。
macro_rules! skin_ov {
    ($skin:expr, $dark:expr, { $($field:ident : $val:expr),+ $(,)? }) => {
        SkinEntry {
            skin: $skin,
            dark: $dark,
            ov: SkinOverride { $($field: Some($val),)+ ..SkinOverride::EMPTY },
        }
    };
}

struct SkinEntry {
    skin: Skin,
    dark: bool,
    ov: SkinOverride,
}

// =====================================================================
//  基础主题 Orbit（§3）
// =====================================================================

const BASE_DARK: Theme = Theme {
    key: "orbit_dark",
    name: "Orbit · 深色",
    skin: Skin::Orbit,
    dark: true,
    recommended_alpha: 0.80,

    surface_dock: 0xCC_20_24_2B,
    surface_raised: 0xF2_2A_2F_37,
    surface_sunken: 0xFF_1A_1D_21,
    surface_hover: 0x1F_FF_FF_FF,
    surface_pressed: 0x2E_FF_FF_FF,
    surface_field: 0xFF_23_28_2F,
    surface_popup: 0xFF_26_2C_34,
    surface_track: 0x33_FF_FF_FF,
    surface_thumb: 0xFF_73_7B_85,
    surface_widget: 0xFF_20_24_2B,
    text_primary: 0xFF_FF_FF_FF,
    text_secondary: 0xFF_C9_CF_D8,
    text_muted: 0xFF_8C_93_9C,
    border_subtle: 0x1A_FF_FF_FF,
    border_strong: 0x2E_FF_FF_FF,
    border_field: 0x3D_FF_FF_FF,
    border_dock: 0x33_FF_FF_FF,
    sheen: sheen3(0x33_FF_FF_FF, 0x14_FF_FF_FF, 0x00_FF_FF_FF),
    shadow_dock: 0xFF_00_00_00,
    accent: 0xFF_4C_9A_FF,
    accent_text: 0xFF_0B_12_20,
    danger: 0xFF_FF_6B_6B,
    success: 0xFF_6F_D0_8C,
    warning: 0xFF_E8_A4_00,
    // 规格未给 Orbit 的圆角字面量，沿用 Rust 侧既有视觉值
    radius_dock: 22.0,
    radius_island: 20.0,
    radius_popup: 12.0,
    icon_dim: 0xB0_FF_FF_FF,
    divider: 0x1A_FF_FF_FF,
    tip_bg: 0xFF_26_2C_34,
    tip_text: 0xFF_FF_FF_FF,
    pin: 0xFF_4C_9A_FF,
    sun: 0xFF_D8_A8_5C,
    moon: 0xFF_8A_8C_A0,
    rain: 0xFF_7F_A0_B8,
    cloud: 0xFF_A8_A4_98,
};

const BASE_LIGHT: Theme = Theme {
    key: "orbit_light",
    name: "Orbit · 浅色",
    skin: Skin::Orbit,
    dark: false,
    recommended_alpha: 0.80,

    surface_dock: 0xE8_F7_F8_FA,
    surface_raised: 0xFF_F7_F8_FA,
    surface_sunken: 0xFF_EF_F1_F4,
    surface_hover: 0x14_1A_1D_21,
    surface_pressed: 0x24_1A_1D_21,
    surface_field: 0xFF_FF_FF_FF,
    surface_popup: 0xFF_FF_FF_FF,
    surface_track: 0x22_1A_1D_21,
    surface_thumb: 0xFF_A8_AE_B8,
    surface_widget: 0xFF_F7_F8_FA,
    text_primary: 0xFF_1A_1D_21,
    text_secondary: 0xFF_5A_61_69,
    text_muted: 0xFF_8C_93_9C,
    border_subtle: 0x14_1A_1D_21,
    border_strong: 0x24_1A_1D_21,
    border_field: 0x33_1A_1D_21,
    border_dock: 0x66_FF_FF_FF,
    sheen: sheen3(0x66_FF_FF_FF, 0x26_FF_FF_FF, 0x00_FF_FF_FF),
    shadow_dock: 0xFF_2A_2F_37,
    accent: 0xFF_2B_6C_B0,
    accent_text: 0xFF_FF_FF_FF,
    danger: 0xFF_C0_39_2B,
    success: 0xFF_2D_7D_46,
    warning: 0xFF_B8_79_00,
    radius_dock: 22.0,
    radius_island: 20.0,
    radius_popup: 12.0,
    icon_dim: 0xA0_1A_1D_21,
    divider: 0x14_1A_1D_21,
    tip_bg: 0xFF_FF_FF_FF,
    tip_text: 0xFF_1A_1D_21,
    pin: 0xFF_2B_6C_B0,
    sun: 0xFF_E8_A1_00,
    moon: 0xFF_5B_7F_B5,
    rain: 0xFF_2F_7D_C4,
    cloud: 0xFF_7A_84_8E,
};

// =====================================================================
//  六套皮肤覆盖字典（§4）；Surface.Dock/Raised 的 alpha 仅为对照，运行时被覆写
// =====================================================================

const OVERRIDES: &[SkinEntry] = &[
    // ---------- Fluent（§4.2）----------
    skin_ov!(Skin::Fluent, true, {
        surface_dock: 0xCC_20_20_20, surface_raised: 0xF2_26_26_26,
        surface_sunken: 0xFF_17_17_17, surface_hover: 0x1F_FF_FF_FF,
        surface_pressed: 0x2E_FF_FF_FF, surface_field: 0xFF_2B_2B_2B,
        surface_popup: 0xFF_2C_2C_2C, surface_track: 0x33_FF_FF_FF,
        surface_thumb: 0xFF_75_75_75, text_primary: 0xFF_FF_FF_FF,
        text_secondary: 0xFF_C8_C8_C8, text_muted: 0xFF_8A_8A_8A,
        border_subtle: 0x1F_FF_FF_FF, border_strong: 0x2E_FF_FF_FF,
        border_field: 0x3D_FF_FF_FF, border_dock: 0x14_FF_FF_FF,
        sheen: sheen2(0x00_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_00_00_00, accent: 0xFF_4C_C2_FF,
        accent_text: 0xFF_00_1B_33, radius_dock: 10.0,
        radius_island: 10.0, radius_popup: 8.0,
    }),
    skin_ov!(Skin::Fluent, false, {
        surface_dock: 0xCC_F3_F3_F3, surface_raised: 0xF2_FA_FA_FA,
        surface_sunken: 0xFF_EE_EE_EE, surface_hover: 0x14_00_00_00,
        surface_pressed: 0x22_00_00_00, surface_field: 0xFF_FF_FF_FF,
        surface_popup: 0xFF_F9_F9_F9, surface_track: 0x26_00_00_00,
        surface_thumb: 0xFF_8A_8A_8A, text_primary: 0xFF_1A_1A_1A,
        text_secondary: 0xFF_5A_5A_5A, text_muted: 0xFF_8A_8A_8A,
        border_subtle: 0x1A_00_00_00, border_strong: 0x2E_00_00_00,
        border_field: 0x33_00_00_00, border_dock: 0x14_00_00_00,
        sheen: sheen2(0x00_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_2A_2A_2A, accent: 0xFF_00_67_C0,
        accent_text: 0xFF_FF_FF_FF, radius_dock: 10.0,
        radius_island: 10.0, radius_popup: 8.0,
    }),

    // ---------- Translucent（§4.3）----------
    skin_ov!(Skin::Translucent, true, {
        surface_dock: 0xFF_00_00_00, surface_raised: 0xE6_12_12_12,
        surface_sunken: 0xFF_0A_0A_0A, surface_hover: 0x1F_FF_FF_FF,
        surface_pressed: 0x2E_FF_FF_FF, surface_field: 0xFF_14_14_14,
        surface_popup: 0xFF_18_18_18, surface_track: 0x26_FF_FF_FF,
        surface_thumb: 0xFF_9A_9A_9A, text_primary: 0xFF_FF_FF_FF,
        text_secondary: 0xFF_CC_CC_CC, text_muted: 0xFF_8F_8F_8F,
        border_subtle: 0x24_FF_FF_FF, border_strong: 0x38_FF_FF_FF,
        border_field: 0x45_FF_FF_FF, border_dock: 0x30_FF_FF_FF,
        sheen: sheen2(0x00_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_00_00_00, accent: 0xFF_7C_B8_FF,
        accent_text: 0xFF_0B_12_20, radius_dock: 10.0,
        radius_island: 10.0, radius_popup: 8.0,
    }),
    skin_ov!(Skin::Translucent, false, {
        surface_dock: 0xFF_FF_FF_FF, surface_raised: 0xF2_FF_FF_FF,
        surface_sunken: 0xFF_F2_F2_F2, surface_hover: 0x14_00_00_00,
        surface_pressed: 0x22_00_00_00, surface_field: 0xFF_FF_FF_FF,
        surface_popup: 0xFF_F8_F8_F8, surface_track: 0x20_00_00_00,
        surface_thumb: 0xFF_9A_9A_9A, text_primary: 0xFF_14_14_14,
        text_secondary: 0xFF_4A_4A_4A, text_muted: 0xFF_8A_8A_8A,
        border_subtle: 0x22_00_00_00, border_strong: 0x38_00_00_00,
        border_field: 0x44_00_00_00, border_dock: 0x2B_00_00_00,
        sheen: sheen2(0x00_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_2A_2A_2A, accent: 0xFF_2B_6C_B0,
        accent_text: 0xFF_FF_FF_FF, radius_dock: 10.0,
        radius_island: 10.0, radius_popup: 8.0,
    }),

    // ---------- Flat（§4.4）----------
    skin_ov!(Skin::Flat, true, {
        surface_dock: 0xFF_1E_1E_22, surface_raised: 0xFF_2A_2A_2F,
        surface_sunken: 0xFF_14_14_17, surface_hover: 0x1F_FF_FF_FF,
        surface_pressed: 0x2E_FF_FF_FF, surface_field: 0xFF_26_26_2B,
        surface_popup: 0xFF_2A_2A_2F, surface_track: 0x33_FF_FF_FF,
        surface_thumb: 0xFF_6E_6E_76, text_primary: 0xFF_FF_FF_FF,
        text_secondary: 0xFF_C2_C2_C8, text_muted: 0xFF_84_84_8C,
        border_subtle: 0x0F_FF_FF_FF, border_strong: 0x1F_FF_FF_FF,
        border_field: 0x2E_FF_FF_FF, border_dock: 0x00_FF_FF_FF,
        sheen: sheen2(0x00_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_00_00_00, accent: 0xFF_5B_8D_EF,
        accent_text: 0xFF_0B_12_20, radius_dock: 12.0,
        radius_island: 12.0, radius_popup: 8.0,
    }),
    skin_ov!(Skin::Flat, false, {
        surface_dock: 0xFF_FA_FA_FA, surface_raised: 0xFF_FF_FF_FF,
        surface_sunken: 0xFF_EF_EF_EF, surface_hover: 0x10_00_00_00,
        surface_pressed: 0x1C_00_00_00, surface_field: 0xFF_FF_FF_FF,
        surface_popup: 0xFF_FF_FF_FF, surface_track: 0x22_00_00_00,
        surface_thumb: 0xFF_8A_8A_8A, text_primary: 0xFF_17_17_1A,
        text_secondary: 0xFF_4A_4A_4E, text_muted: 0xFF_85_85_8A,
        border_subtle: 0x0F_00_00_00, border_strong: 0x1F_00_00_00,
        border_field: 0x2E_00_00_00, border_dock: 0x00_00_00_00,
        sheen: sheen2(0x00_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_3A_3A_40, accent: 0xFF_2B_6C_B0,
        accent_text: 0xFF_FF_FF_FF, radius_dock: 12.0,
        radius_island: 12.0, radius_popup: 8.0,
    }),

    // ---------- Neon（§4.5）----------
    skin_ov!(Skin::Neon, true, {
        surface_dock: 0xE6_10_10_18, surface_raised: 0xF2_16_16_20,
        surface_sunken: 0xFF_0B_0B_12, surface_hover: 0x26_7F_77_DD,
        surface_pressed: 0x3D_7F_77_DD, surface_field: 0xFF_16_16_1F,
        surface_popup: 0xFF_18_18_24, surface_track: 0x33_7F_77_DD,
        surface_thumb: 0xFF_7F_77_DD, text_primary: 0xFF_F2_F0_FF,
        text_secondary: 0xFF_C5_C0_F0, text_muted: 0xFF_8B_86_B8,
        border_subtle: 0x2E_7F_77_DD, border_strong: 0x47_7F_77_DD,
        border_field: 0x57_7F_77_DD, border_dock: 0x38_7F_77_DD,
        sheen: sheen2(0x22_7F_77_DD, 0x00_7F_77_DD),
        shadow_dock: 0xFF_0B_0B_12, accent: 0xFF_37_E5_FF,
        accent_text: 0xFF_00_13_18, danger: 0xFF_FF_5C_7A,
        success: 0xFF_3D_FF_A2, warning: 0xFF_FF_C9_4A,
        radius_dock: 10.0, radius_island: 10.0, radius_popup: 8.0,
    }),
    skin_ov!(Skin::Neon, false, {
        surface_dock: 0xF2_F4_F4_FF, surface_raised: 0xF2_FB_FB_FF,
        surface_sunken: 0xFF_E9_E9_F5, surface_hover: 0x14_7F_77_DD,
        surface_pressed: 0x22_7F_77_DD, surface_field: 0xFF_FF_FF_FF,
        surface_popup: 0xFF_F6_F6_FF, surface_track: 0x26_7F_77_DD,
        surface_thumb: 0xFF_7F_77_DD, text_primary: 0xFF_16_14_2B,
        text_secondary: 0xFF_4A_47_80, text_muted: 0xFF_83_7F_AB,
        border_subtle: 0x1F_7F_77_DD, border_strong: 0x33_7F_77_DD,
        border_field: 0x44_7F_77_DD, border_dock: 0x2E_7F_77_DD,
        sheen: sheen2(0x00_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_4A_47_80, accent: 0xFF_6C_33_D9,
        accent_text: 0xFF_FF_FF_FF, radius_dock: 10.0,
        radius_island: 10.0, radius_popup: 8.0,
    }),

    // ---------- Mac（§4.6）----------
    skin_ov!(Skin::Mac, true, {
        surface_dock: 0xCC_1C_1C_1E, surface_raised: 0xF2_2C_2C_2E,
        surface_sunken: 0xFF_10_10_12, surface_hover: 0x24_FF_FF_FF,
        surface_pressed: 0x38_FF_FF_FF, surface_field: 0xFF_23_23_25,
        surface_popup: 0xFF_27_27_29, surface_track: 0x33_FF_FF_FF,
        surface_thumb: 0xFF_5A_5A_5E, text_primary: 0xFF_FF_FF_FF,
        text_secondary: 0xFF_D8_D8_DC, text_muted: 0xFF_98_98_9E,
        border_subtle: 0x1F_FF_FF_FF, border_strong: 0x2E_FF_FF_FF,
        border_field: 0x3D_FF_FF_FF, border_dock: 0x45_FF_FF_FF,
        sheen: sheen2(0x26_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_00_00_00, accent: 0xFF_0A_84_FF,
        accent_text: 0xFF_FF_FF_FF, radius_dock: 20.0,
        radius_island: 19.0, radius_popup: 12.0,
    }),
    skin_ov!(Skin::Mac, false, {
        surface_dock: 0xCC_F6_F6_F8, surface_raised: 0xF2_FF_FF_FF,
        surface_sunken: 0xFF_E8_E8_EC, surface_hover: 0x18_00_00_00,
        surface_pressed: 0x26_00_00_00, surface_field: 0xFF_FF_FF_FF,
        surface_popup: 0xFF_FA_FA_FC, surface_track: 0x22_00_00_00,
        surface_thumb: 0xFF_9A_9A_A0, text_primary: 0xFF_1D_1D_1F,
        text_secondary: 0xFF_51_51_54, text_muted: 0xFF_86_86_8B,
        border_subtle: 0x1F_00_00_00, border_strong: 0x33_00_00_00,
        border_field: 0x40_00_00_00, border_dock: 0x59_FF_FF_FF,
        sheen: sheen2(0x66_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_3A_3A_3E, accent: 0xFF_00_7A_FF,
        accent_text: 0xFF_FF_FF_FF, radius_dock: 20.0,
        radius_island: 19.0, radius_popup: 12.0,
    }),

    // ---------- Glass（§4.7）----------
    skin_ov!(Skin::Glass, true, {
        surface_dock: 0x59_00_00_00, surface_raised: 0x8C_10_10_1A,
        surface_sunken: 0x33_00_00_00, surface_hover: 0x24_FF_FF_FF,
        surface_pressed: 0x3D_FF_FF_FF, surface_field: 0x8C_14_14_19,
        surface_popup: 0x99_16_16_1C, surface_track: 0x33_FF_FF_FF,
        surface_thumb: 0xFF_B0_B0_B8, text_primary: 0xFF_F4_F4_F8,
        text_secondary: 0xFF_D0_D0_D8, text_muted: 0xFF_9A_9A_A4,
        border_subtle: 0x2E_FF_FF_FF, border_strong: 0x47_FF_FF_FF,
        border_field: 0x5C_FF_FF_FF, border_dock: 0x66_FF_FF_FF,
        sheen: sheen2(0x26_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_10_10_18, accent: 0xFF_7C_D4_FF,
        accent_text: 0xFF_00_1B_33, radius_dock: 18.0,
        radius_island: 17.0, radius_popup: 12.0,
    }),
    skin_ov!(Skin::Glass, false, {
        surface_dock: 0x66_FF_FF_FF, surface_raised: 0xA6_FF_FF_FF,
        surface_sunken: 0x44_FF_FF_FF, surface_hover: 0x26_FF_FF_FF,
        surface_pressed: 0x40_FF_FF_FF, surface_field: 0xA6_FF_FF_FF,
        surface_popup: 0xB3_FF_FF_FF, surface_track: 0x33_00_00_00,
        surface_thumb: 0xFF_8E_8E_96, text_primary: 0xFF_14_14_1A,
        text_secondary: 0xFF_3A_3A_44, text_muted: 0xFF_6E_6E_78,
        border_subtle: 0x40_FF_FF_FF, border_strong: 0x59_FF_FF_FF,
        border_field: 0x73_FF_FF_FF, border_dock: 0x80_FF_FF_FF,
        sheen: sheen2(0x66_FF_FF_FF, 0x00_FF_FF_FF),
        shadow_dock: 0xFF_2A_2A_34, accent: 0xFF_1F_6F_EB,
        accent_text: 0xFF_FF_FF_FF, radius_dock: 18.0,
        radius_island: 17.0, radius_popup: 12.0,
    }),
];

fn with_alpha(c: u32, a: u32) -> u32 {
    (a << 24) | (c & 0x00FF_FFFF)
}

/// 合并一层皮肤覆盖；Rust 独有派生位在这里统一生成。
fn build(base: &Theme, e: &SkinEntry) -> Theme {
    let ov = e.ov;
    let mut t = *base;
    t.key = if e.dark {
        match e.skin {
            Skin::Orbit => "orbit_dark",
            Skin::Fluent => "fluent_dark",
            Skin::Translucent => "translucent_dark",
            Skin::Flat => "flat_dark",
            Skin::Neon => "neon_dark",
            Skin::Mac => "mac_dark",
            Skin::Glass => "glass_dark",
        }
    } else {
        match e.skin {
            Skin::Orbit => "orbit_light",
            Skin::Fluent => "fluent_light",
            Skin::Translucent => "translucent_light",
            Skin::Flat => "flat_light",
            Skin::Neon => "neon_light",
            Skin::Mac => "mac_light",
            Skin::Glass => "glass_light",
        }
    };
    t.name = match e.skin {
        Skin::Orbit => if e.dark { "Orbit · 深色" } else { "Orbit · 浅色" },
        Skin::Fluent => if e.dark { "Fluent · 深色" } else { "Fluent · 浅色" },
        Skin::Translucent => if e.dark { "半透明 · 深色" } else { "半透明 · 浅色" },
        Skin::Flat => if e.dark { "扁平 · 深色" } else { "扁平 · 浅色" },
        Skin::Neon => if e.dark { "霓虹 · 深色" } else { "霓虹 · 浅色" },
        Skin::Mac => if e.dark { "macOS · 深色" } else { "macOS · 浅色" },
        Skin::Glass => if e.dark { "玻璃 · 深色" } else { "玻璃 · 浅色" },
    };
    t.skin = e.skin;
    t.dark = e.dark;
    t.recommended_alpha = e.skin.recommended_alpha();

    t.surface_dock = ov.surface_dock.unwrap_or(base.surface_dock);
    t.surface_raised = ov.surface_raised.unwrap_or(base.surface_raised);
    t.surface_sunken = ov.surface_sunken.unwrap_or(base.surface_sunken);
    t.surface_hover = ov.surface_hover.unwrap_or(base.surface_hover);
    t.surface_pressed = ov.surface_pressed.unwrap_or(base.surface_pressed);
    t.surface_field = ov.surface_field.unwrap_or(base.surface_field);
    t.surface_popup = ov.surface_popup.unwrap_or(base.surface_popup);
    t.surface_track = ov.surface_track.unwrap_or(base.surface_track);
    t.surface_thumb = ov.surface_thumb.unwrap_or(base.surface_thumb);
    // Surface.Widget：RGB 取 Dock，alpha 恒 1.0（规格 §1.1）
    t.surface_widget = with_alpha(t.surface_dock, 0xFF);
    t.text_primary = ov.text_primary.unwrap_or(base.text_primary);
    t.text_secondary = ov.text_secondary.unwrap_or(base.text_secondary);
    t.text_muted = ov.text_muted.unwrap_or(base.text_muted);
    t.border_subtle = ov.border_subtle.unwrap_or(base.border_subtle);
    t.border_strong = ov.border_strong.unwrap_or(base.border_strong);
    t.border_field = ov.border_field.unwrap_or(base.border_field);
    t.border_dock = ov.border_dock.unwrap_or(base.border_dock);
    t.sheen = ov.sheen.unwrap_or(base.sheen);
    t.shadow_dock = ov.shadow_dock.unwrap_or(base.shadow_dock);
    t.accent = ov.accent.unwrap_or(base.accent);
    t.accent_text = ov.accent_text.unwrap_or(base.accent_text);
    t.danger = ov.danger.unwrap_or(base.danger);
    t.success = ov.success.unwrap_or(base.success);
    t.warning = ov.warning.unwrap_or(base.warning);
    t.radius_dock = ov.radius_dock.unwrap_or(base.radius_dock);
    t.radius_island = ov.radius_island.unwrap_or(base.radius_island);
    t.radius_popup = ov.radius_popup.unwrap_or(base.radius_popup);

    // ---- Rust 独有位的派生规则（规格未定义，固定映射到现有 token）----
    t.icon_dim = t.text_muted;
    t.divider = t.border_subtle;
    t.tip_bg = t.surface_popup;
    t.tip_text = t.text_primary;
    t.pin = t.accent;
    // 天气语义色保持基础主题的固定色板（皮肤不覆写）
    t.sun = base.sun;
    t.moon = base.moon;
    t.rain = base.rain;
    t.cloud = base.cloud;
    t
}

/// 14 套完整主题（7 皮肤 × 深浅），首次访问时合并一次。
static ALL: OnceLock<Vec<Theme>> = OnceLock::new();

pub fn all() -> &'static [Theme] {
    ALL.get_or_init(|| {
        let mut v = Vec::with_capacity(16);
        for base in [BASE_LIGHT, BASE_DARK] {
            v.push(build(&base, &SkinEntry { skin: Skin::Orbit, dark: base.dark, ov: SkinOverride::EMPTY }));
        }
        for e in OVERRIDES {
            v.push(build(if e.dark { &BASE_DARK } else { &BASE_LIGHT }, e));
        }
        v
    })
}

/// 当前主题下标。绘制路径每帧大量读取，用原子量做无锁读。
static CUR: AtomicUsize = AtomicUsize::new(0);

#[inline]
pub fn cur() -> &'static Theme {
    let list = all();
    let i = CUR.load(Ordering::Relaxed);
    &list[if i < list.len() { i } else { 0 }]
}

pub fn set_index(i: usize) {
    CUR.store(if i < all().len() { i } else { 0 }, Ordering::Relaxed);
}

#[inline]
pub fn index() -> usize {
    let i = CUR.load(Ordering::Relaxed);
    if i < all().len() { i } else { 0 }
}

/// 按 key 找下标（读 `settings.txt` 时用）
pub fn index_of(key: &str) -> Option<usize> {
    let key = key.trim().to_ascii_lowercase();
    all().iter().position(|t| t.key == key)
}

/// 按 皮肤 + 明暗 找下标
pub fn index_of_skin_dark(skin: Skin, dark: bool) -> Option<usize> {
    all().iter().position(|t| t.skin == skin && t.dark == dark)
}

/// 当前皮肤
#[inline]
pub fn skin() -> Skin {
    cur().skin
}

/// 当前是否深色
#[inline]
pub fn is_dark() -> bool {
    cur().dark
}

/// 设置页皮肤下拉用：皮肤 Id → 该皮肤浅色下标
pub fn first_index_of_skin(skin: Skin) -> Option<usize> {
    index_of_skin_dark(skin, false)
}

/// 解析设置页的皮肤 Id（不认识返回 None）
pub fn parse_skin(s: &str) -> Option<Skin> {
    Skin::parse(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_findable() {
        for (i, t) in all().iter().enumerate() {
            assert_eq!(index_of(t.key), Some(i), "key 反查不到：{}", t.key);
        }
        assert_eq!(all().len(), 14);
        let n = all().len();
        assert_eq!(all().iter().filter(|t| t.key == all()[0].key).count(), 1);
        assert!(n >= 14);
    }

    #[test]
    fn each_skin_has_both_modes() {
        for s in Skin::ALL {
            let light = all().iter().find(|t| t.skin == s && !t.dark);
            let dark = all().iter().find(|t| t.skin == s && t.dark);
            assert!(light.is_some(), "{:?} 缺浅色变体", s);
            assert!(dark.is_some(), "{:?} 缺深色变体", s);
        }
    }

    #[test]
    fn set_index_clamps() {
        set_index(9999);
        assert_eq!(index(), 0);
        set_index(1);
        assert_eq!(index(), 1);
        set_index(0);
        assert_eq!(cur().key, "orbit_light");
    }

    #[test]
    fn widget_alpha_is_always_opaque_and_dock_rgb() {
        for t in all() {
            assert_eq!(t.surface_widget >> 24, 0xFF, "{} Widget alpha 不是 1.0", t.key);
            assert_eq!(
                t.surface_widget & 0x00FF_FFFF,
                t.surface_dock & 0x00FF_FFFF,
                "{} Widget RGB 没取 Dock",
                t.key
            );
        }
    }

    #[test]
    fn sheen_stops_are_sorted() {
        for t in all() {
            assert!(t.sheen.len >= 2 && t.sheen.len <= 3);
            for i in 1..t.sheen.len {
                assert!(t.sheen.stops[i].1 > t.sheen.stops[i - 1].1, "{} 渐变 stop 未升序", t.key);
            }
            assert_eq!(t.sheen.stops[0].1, 0.0);
            assert_eq!(t.sheen.stops[t.sheen.len - 1].1, 1.0);
        }
    }

    /// 圆角不能为负、透明色不能全透明（否则整个窗口看不见）
    #[test]
    fn theme_values_are_sane() {
        for t in all() {
            assert!(t.radius_dock >= 0.0 && t.radius_island >= 0.0 && t.radius_popup >= 0.0);
            assert_ne!(t.surface_dock >> 24, 0, "{} 的 Dock 底色全透明了", t.key);
            assert_ne!(t.surface_raised >> 24, 0, "{} 的面板底全透明了", t.key);
            assert_ne!(t.text_primary & 0xFF_FF_FF, 0, "{} 的文字全黑看不见", t.key);
        }
    }

    fn srgb_to_lin(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: [f32; 3]) -> f32 {
        0.2126 * srgb_to_lin(c[0]) + 0.7152 * srgb_to_lin(c[1]) + 0.0722 * srgb_to_lin(c[2])
    }

    fn channels(argb: u32) -> [f32; 3] {
        [
            ((argb >> 16) & 0xFF) as f32 / 255.0,
            ((argb >> 8) & 0xFF) as f32 / 255.0,
            (argb & 0xFF) as f32 / 255.0,
        ]
    }

    fn over(fg: u32, bg: [f32; 3]) -> [f32; 3] {
        let a = ((fg >> 24) & 0xFF) as f32 / 255.0;
        let f = channels(fg);
        [
            f[0] * a + bg[0] * (1.0 - a),
            f[1] * a + bg[1] * (1.0 - a),
            f[2] * a + bg[2] * (1.0 - a),
        ]
    }

    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn panel_of(t: &Theme) -> [f32; 3] {
        over(t.surface_raised, if t.dark { [0.0; 3] } else { [1.0; 3] })
    }

    fn with_a(c: u32, a: f32) -> u32 {
        let a = (a.clamp(0.0, 1.0) * 255.0).round() as u32;
        (a << 24) | (c & 0x00FF_FFFF)
    }

    #[test]
    fn derived_hover_and_button_colors_are_discernible() {
        for t in all() {
            let panel = panel_of(t);
            let tab_hot = contrast(over(with_a(t.text_primary, 0.08), panel), panel);
            assert!(tab_hot >= 1.06, "{} 标签页悬停底几乎不可辨（{tab_hot:.3}:1）", t.key);
            let ph = contrast(over(with_a(t.text_primary, 0.15), panel), panel);
            assert!(ph >= 1.15, "{} 音乐条占位圆几乎不可辨（{ph:.3}:1）", t.key);
            let ring = contrast(over(with_a(t.text_primary, 0.25), panel), panel);
            assert!(ring >= 1.28, "{} 封面描边几乎不可辨（{ring:.3}:1）", t.key);
            let disk = over(with_a(t.surface_raised, 0.65), panel);
            let glyph = contrast(over(t.text_primary, disk), disk);
            assert!(glyph >= 5.5, "{} 播放按钮字形对比度不足（{glyph:.2}:1）", t.key);
        }
    }

    #[test]
    fn text_contrast_is_readable_in_every_theme() {
        for t in all() {
            let panel = panel_of(t);
            let body = contrast(over(t.text_secondary, panel), panel);
            assert!(body >= 5.0, "{} 正文对比度只有 {body:.2}:1", t.key);

            let strong = contrast(over(t.text_primary, panel), panel);
            assert!(strong >= 6.5, "{} 主文字对比度只有 {strong:.2}:1", t.key);

            let weak_alpha = if t.dark { 0xA8u32 } else { 0xB8u32 };
            let weak = contrast(
                over((weak_alpha << 24) | (t.text_primary & 0x00FF_FFFF), panel),
                panel,
            );
            assert!(weak >= 3.8, "{} 说明文字对比度只有 {weak:.2}:1", t.key);

            let accent = contrast(over(t.accent, panel), panel);
            assert!(accent >= 2.5, "{} 强调色对比度只有 {accent:.2}:1", t.key);

            let pill = over(t.surface_dock, panel);
            let on_pill = contrast(over(t.text_primary, pill), pill);
            assert!(on_pill >= 6.0, "{} 胶囊文字对比度只有 {on_pill:.2}:1", t.key);
        }
    }
}
