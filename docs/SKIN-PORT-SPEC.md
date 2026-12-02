# Orbit 皮肤系统 → Rust 移植规格

> 本文是**自包含规格**：把 Orbit-C# 的主题皮肤系统完整导出，供 AI 在 Orbit-Rust 中独立实现同等功能，无需回读 C# 源码。  
> 颜色格式：C# 原文为 `#AARRGGBB`，Rust `theme.rs` 用 `0xAARRGGBB`——**逐字节照搬，把 `#` 换成 `0x`** 即可，两者字节序一致。  
> 数据提取自 `Orbit-C#/src/Orbit.App/Themes/*.xaml`、`Theming/ThemeService.cs`、`Views/SettingsWindow.xaml(.cs)`、`Orbit.Core/Settings/OrbitSettings.cs`。

---

## 1. 设计模型（必须准确理解，否则移植会错）

C# 的皮肤不是"另一套主题"，而是**叠加在深/浅主题之上的覆盖层**，与明暗正交。四层合并顺序：

```
Sizes.xaml → Theme.{Dark|Light}.xaml → Controls. xaml → Skin.{Id}.{Dark|Light}.xaml（最后，覆盖）
```

- **皮肤 = 只写"与默认不同"的 token**，没写的键回落到基础主题。
- **每套皮肤 × 深/浅各一份字典**（Orbit 是唯一例外：无字典，直接用基础主题）。
- 共 7 套皮肤：Orbit（基础）/ Fluent / Translucent / Flat / Neon / Mac / Glass。

### 1.1 透明度的关键语义（最容易移植错的一点）

`ThemeService.ApplyOpacity()` 的规则，**只有三个表面被用户透明度滑杆覆写，其余 token 的 alpha 完全来自皮肤字典**：

| token                                    | 最终 alpha                              | RGB 来源                       |
| ---------------------------------------- | ------------------------------------- | ---------------------------- |
| `Surface.Dock`                           | `o` = 用户滑杆值（0.25~1.0）                 | 皮肤字典里 `Surface.Dock` 的 RGB   |
| `Surface.Raised`                         | `min(1.0, o + 0.15)`（比 Dock 稍实，保文字对比） | 皮肤字典里 `Surface.Raised` 的 RGB |
| `Surface.Widget`                         | 恒为 1.0（嵌壁纸层的挂件不能透明露黑）                 | 皮肤字典里 `Surface.Dock` 的 RGB   |
| 其他所有 `Surface.*` / `Text.*` / `Border.*` | 皮肤字典原样                                | 皮肤字典原样                       |

**结论**：皮肤字典里 `Surface.Dock` / `Surface.Raised` 自带的 alpha 字节在运行时**被忽略**，只有 RGB 生效；滑杆决定最终底板透明度。切皮肤时 `SetSkin()` 会先把滑杆设为该皮肤的"推荐透明度"，再套用上表——所以"皮肤外观 = 皮肤 RGB + 推荐 alpha"。

### 1.2 切皮肤的联动（`ThemeService.SetSkin`）

1. 归一化 Id（不认识 → Orbit）。
2. 写 `_settings.Skin`。
3. **把滑杆设为该皮肤推荐透明度**（见 §4 表）。
4. 换深/浅主题时：重挂对应明暗变体的皮肤字典，再重套透明度。
5. 持久化到 `settings.json`，触发 `Changed` 事件（窗口按需重绘）。

设置页 UI：主题下拉 + 皮肤下拉 + 不透明度滑杆（25~100%）。切皮肤后滑杆回显推荐值；拖滑杆只改 alpha，不换皮肤。

---

## 2. Token 清单与语义（消费位置）

界面 XAML 所有颜色/圆角都走 `DynamicResource`，换字典即全量重解析。各 token 的用途与消费点：

| token                                            | 语义                        | 主要消费点                                                 |
| ------------------------------------------------ | ------------------------- | ----------------------------------------------------- |
| `Surface.Dock`                                   | Dock 底板基色                 | ThemeService 覆写 alpha；天气挂件 RGB 来源                     |
| `Surface.Raised`                                 | 弹出面板/浮层底色                 | 主题覆写 alpha；`OrbitWindow` 标题栏                          |
| `Surface.Sunken`                                 | 凹陷区底色                     | 控件样式                                                  |
| `Surface.Hover` / `Surface.Pressed`              | 悬停/按下态                    | Controls.xaml（各 14/6 处）                               |
| `Surface.Field` / `Surface.Popup`                | 输入框 / 下拉弹出层（**不参与透明度覆写**） | 控件样式，低透明度下仍可读                                         |
| `Surface.Track` / `Surface.Thumb`                | 滑轨 / 滑钮                   | Slider 样式                                             |
| `Surface.Widget`                                 | 天气挂件底色                    | `WeatherCard`，alpha 恒 1.0                             |
| `Text.Primary` / `Secondary` / `Muted`           | 三级文字                      | Controls.xaml（23/9/5 处）                               |
| `Border.Subtle` / `Strong` / `Field`             | 三级描边                      | Controls.xaml（8/8/5 处）                                |
| `Border.Dock`                                    | Dock 玻璃亮边（比普通浮层亮一档）       | Dock 底板                                               |
| `Dock.Sheen.Horizontal/Vertical`                 | Dock 玻璃高光渐变               | 横 Dock 自上而下、竖 Dock 自左而右                               |
| `Shadow.Dock`                                    | 底板投影色                     | `DockWindow` / `StartMenuWindow` 的 `DropShadowEffect` |
| `Accent` / `Accent.Text`                         | 强调色 / 强调底上的文字             | Controls.xaml（15 / 1 处）、`OrbitSurface` 标题线            |
| `Danger` / `Success` / `Warning`                 | 语义色（仅基础主题与 Neon.Dark 定义）  | 控件样式                                                  |
| `Radius.Dock` / `Radius.Island` / `Radius.Popup` | 底板 / 悬浮岛 / 弹出层圆角          | 圆角资源                                                  |

尺寸 token（`Sizes.xaml`，约 60 个）**不随皮肤变化**，只在"界面尺度"变化时改；与皮肤移植无关，Rust 侧已有编译期尺寸常量，不必照搬。唯一例外：`Radius.Dock` / `Radius.Island` / `Radius.Popup` 三个圆角**随皮肤变**，见 §4。

---

## 3. 基础主题（Orbit，无覆盖字典）

### Theme.Dark（Orbit 默认深色）

**Palette（原始色板，字面量只应出现在这里）**

| token             | 值           | token            | 值           |
| ----------------- | ----------- | ---------------- | ----------- |
| Palette.Ink900    | `#FF1A1D21` | Palette.Gray200  | `#FFC9CFD8` |
| Palette.Ink800    | `#FF20242B` | Palette.Gray400  | `#FF8C939C` |
| Palette.Ink700    | `#FF2A2F37` | Palette.Gray600  | `#FF5A6169` |
| Palette.Ink600    | `#FF343A44` | Palette.Blue400  | `#FF4C9AFF` |
| Palette.White     | `#FFFFFFFF` | Palette.Red400   | `#FFFF6B6B` |
| Palette.SheenTop  | `#33FFFFFF` | Palette.SheenMid | `#14FFFFFF` |
| Palette.SheenNone | `#00FFFFFF` | Palette.Rim      | `#33FFFFFF` |
| Palette.Shadow    | `#FF000000` |                  |             |

**Semantic（界面只引用这段）**

| token           | 值           | token          | 值                  |
| --------------- | ----------- | -------------- | ------------------ |
| Surface.Dock    | `#CC20242B` | Surface.Raised | `#F22A2F37`        |
| Surface.Sunken  | `#FF1A1D21` | Surface.Hover  | `#1FFFFFFF`        |
| Surface.Pressed | `#2EFFFFFF` | Surface.Field  | `#FF23282F`        |
| Surface.Popup   | `#FF262C34` | Surface.Track  | `#33FFFFFF`        |
| Surface.Thumb   | `#FF737B85` | Text.Primary   | `#FFFFFFFF`        |
| Text.Secondary  | `#FFC9CFD8` | Text.Muted     | `#FF8C939C`        |
| Border.Subtle   | `#1AFFFFFF` | Border.Strong  | `#2EFFFFFF`        |
| Border.Field    | `#3DFFFFFF` | Border.Dock    | `#33FFFFFF`（= Rim） |
| Shadow.Dock     | `#FF000000` | Accent         | `#FF4C9AFF`        |
| Accent.Text     | `#FF0B1220` | Danger         | `#FFFF6B6B`        |
| Success         | `#FF6FD08C` | Warning        | `#FFE8A400`        |

**Sheen 渐变（3 stop，H/V 同色，仅方向不同）**：`#33FFFFFF`@0 → `#14FFFFFF`@0.38 → `#00FFFFFF`@1。  
（H: StartPoint 0,0 → 0,1；V: 0,0 → 1,0）

### Theme.Light（Orbit 默认浅色）

Palette 与深色相同的键直接复用；差异：`Palette.Blue600 = #FF2B6CB0`、`Palette.Red600 = #FFC0392B`（深色是 Blue400/Red400）；`SheenTop #66FFFFFF`、`SheenMid #26FFFFFF`、`SheenNone #00FFFFFF`、`Rim #66FFFFFF`、`Shadow #FF2A2F37`。

| token           | 值           | token          | 值                  |
| --------------- | ----------- | -------------- | ------------------ |
| Surface.Dock    | `#E8F7F8FA` | Surface.Raised | `#FFF7F8FA`        |
| Surface.Sunken  | `#FFEFF1F4` | Surface.Hover  | `#141A1D21`        |
| Surface.Pressed | `#241A1D21` | Surface.Field  | `#FFFFFFFF`        |
| Surface.Popup   | `#FFFFFFFF` | Surface.Track  | `#221A1D21`        |
| Surface.Thumb   | `#FFA8AEB8` | Text.Primary   | `#FF1A1D21`        |
| Text.Secondary  | `#FF5A6169` | Text.Muted     | `#FF8C939C`        |
| Border.Subtle   | `#141A1D21` | Border.Strong  | `#241A1D21`        |
| Border.Field    | `#331A1D21` | Border.Dock    | `#66FFFFFF`（= Rim） |
| Shadow.Dock     | `#FF2A2F37` | Accent         | `#FF2B6CB0`        |
| Accent.Text     | `#FFFFFFFF` | Danger         | `#FFC0392B`        |
| Success         | `#FF2D7D46` | Warning        | `#FFB87900`        |

**Sheen（3 stop）**：`#66FFFFFF`@0 → `#26FFFFFF`@0.38 → `#00FFFFFF`@1。

---

## 4. 六套覆盖皮肤的完整数据

**重要**：以下皮肤字典里 `Surface.Dock` / `Surface.Raised` 的 alpha 运行时被滑杆覆写（§1.1），表中保留原值仅为与源字典对照。  
**Sheen**：皮肤字典统一用 **2 stop**（`#X`@0 → `#Y`@1），H/V 同色、仅方向不同；这与基础主题的 3 stop 不同——因为皮肤覆盖的是整个 `LinearGradientBrush`。

### 4.1 推荐透明度（切皮肤时自动套到滑杆）

| 皮肤       | Orbit | Fluent | Translucent | Flat | Neon | Mac  | Glass |
| -------- | ----- | ------ | ----------- | ---- | ---- | ---- | ----- |
| 推荐 alpha | 0.80  | 0.92   | 0.45        | 1.00 | 0.90 | 0.65 | 0.40  |

### 4.2 Fluent（Win11 Fluent，小圆角、近实色、淡蓝强调、无高光）

**Dark / Light**

| token                    | Dark                    | Light                   |
| ------------------------ | ----------------------- | ----------------------- |
| Surface.Dock             | `#CC202020`             | `#CCF3F3F3`             |
| Surface.Raised           | `#F2262626`             | `#F2FAFAFA`             |
| Surface.Sunken           | `#FF171717`             | `#FFEEEEEE`             |
| Surface.Hover            | `#1FFFFFFF`             | `#14000000`             |
| Surface.Pressed          | `#2EFFFFFF`             | `#22000000`             |
| Surface.Field            | `#FF2B2B2B`             | `#FFFFFFFF`             |
| Surface.Popup            | `#FF2C2C2C`             | `#FFF9F9F9`             |
| Surface.Track            | `#33FFFFFF`             | `#26000000`             |
| Surface.Thumb            | `#FF757575`             | `#FF8A8A8A`             |
| Text.Primary             | `#FFFFFFFF`             | `#FF1A1A1A`             |
| Text.Secondary           | `#FFC8C8C8`             | `#FF5A5A5A`             |
| Text.Muted               | `#FF8A8A8A`             | `#FF8A8A8A`             |
| Border.Subtle            | `#1FFFFFFF`             | `#1A000000`             |
| Border.Strong            | `#2EFFFFFF`             | `#2E000000`             |
| Border.Field             | `#3DFFFFFF`             | `#33000000`             |
| Border.Dock              | `#14FFFFFF`             | `#14000000`             |
| Sheen stop0/stop1        | `#00FFFFFF`/`#00FFFFFF` | `#00FFFFFF`/`#00FFFFFF` |
| Shadow.Dock              | `#FF000000`             | `#FF2A2A2A`             |
| Accent                   | `#FF4CC2FF`             | `#FF0067C0`             |
| Accent.Text              | `#FF001B33`             | `#FFFFFFFF`             |
| Radius.Dock/Island/Popup | 10 / 10 / 8             | 10 / 10 / 8             |

### 4.3 Translucent（半透明简约，纯黑/纯白高透、细描边、存在感最低）

| token                    | Dark                    | Light                   |
| ------------------------ | ----------------------- | ----------------------- |
| Surface.Dock             | `#FF000000`             | `#FFFFFFFF`             |
| Surface.Raised           | `#E6121212`             | `#F2FFFFFF`             |
| Surface.Sunken           | `#FF0A0A0A`             | `#FFF2F2F2`             |
| Surface.Hover            | `#1FFFFFFF`             | `#14000000`             |
| Surface.Pressed          | `#2EFFFFFF`             | `#22000000`             |
| Surface.Field            | `#FF141414`             | `#FFFFFFFF`             |
| Surface.Popup            | `#FF181818`             | `#FFF8F8F8`             |
| Surface.Track            | `#26FFFFFF`             | `#20000000`             |
| Surface.Thumb            | `#FF9A9A9A`             | `#FF9A9A9A`             |
| Text.Primary             | `#FFFFFFFF`             | `#FF141414`             |
| Text.Secondary           | `#FFCCCCCC`             | `#FF4A4A4A`             |
| Text.Muted               | `#FF8F8F8F`             | `#FF8A8A8A`             |
| Border.Subtle            | `#24FFFFFF`             | `#22000000`             |
| Border.Strong            | `#38FFFFFF`             | `#38000000`             |
| Border.Field             | `#45FFFFFF`             | `#44000000`             |
| Border.Dock              | `#30FFFFFF`             | `#2B000000`             |
| Sheen stop0/stop1        | `#00FFFFFF`/`#00FFFFFF` | `#00FFFFFF`/`#00FFFFFF` |
| Shadow.Dock              | `#FF000000`             | `#FF2A2A2A`             |
| Accent                   | `#FF7CB8FF`             | `#FF2B6CB0`             |
| Accent.Text              | `#FF0B1220`             | `#FFFFFFFF`             |
| Radius.Dock/Island/Popup | 10 / 10 / 8             | 10 / 10 / 8             |

### 4.4 Flat（扁平纯色，完全不透明实底、几乎无描边、无高光）

| token                    | Dark                    | Light                   |
| ------------------------ | ----------------------- | ----------------------- |
| Surface.Dock             | `#FF1E1E22`             | `#FFFAFAFA`             |
| Surface.Raised           | `#FF2A2A2F`             | `#FFFFFFFF`             |
| Surface.Sunken           | `#FF141417`             | `#FFEFEFEF`             |
| Surface.Hover            | `#1FFFFFFF`             | `#10000000`             |
| Surface.Pressed          | `#2EFFFFFF`             | `#1C000000`             |
| Surface.Field            | `#FF26262B`             | `#FFFFFFFF`             |
| Surface.Popup            | `#FF2A2A2F`             | `#FFFFFFFF`             |
| Surface.Track            | `#33FFFFFF`             | `#22000000`             |
| Surface.Thumb            | `#FF6E6E76`             | `#FF8A8A8A`             |
| Text.Primary             | `#FFFFFFFF`             | `#FF17171A`             |
| Text.Secondary           | `#FFC2C2C8`             | `#FF4A4A4E`             |
| Text.Muted               | `#FF84848C`             | `#FF85858A`             |
| Border.Subtle            | `#0FFFFFFF`             | `#0F000000`             |
| Border.Strong            | `#1FFFFFFF`             | `#1F000000`             |
| Border.Field             | `#2EFFFFFF`             | `#2E000000`             |
| Border.Dock              | `#00FFFFFF`             | `#00000000`             |
| Sheen stop0/stop1        | `#00FFFFFF`/`#00FFFFFF` | `#00FFFFFF`/`#00FFFFFF` |
| Shadow.Dock              | `#FF000000`             | `#FF3A3A40`             |
| Accent                   | `#FF5B8DEF`             | `#FF2B6CB0`             |
| Accent.Text              | `#FF0B1220`             | `#FFFFFFFF`             |
| Radius.Dock/Island/Popup | 12 / 12 / 8             | 12 / 12 / 8             |

### 4.5 Neon（电竞霓虹，墨蓝底、青色强调、紫色描边体系）

**Dark** 额外覆写语义色：`Danger #FFFF5C7A`、`Success #FF3DFFA2`、`Warning #FFFFC94A`。

| token                    | Dark                    | Light                   |
| ------------------------ | ----------------------- | ----------------------- |
| Surface.Dock             | `#E6101018`             | `#F2F4F4FF`             |
| Surface.Raised           | `#F2161620`             | `#F2FBFBFF`             |
| Surface.Sunken           | `#FF0B0B12`             | `#FFE9E9F5`             |
| Surface.Hover            | `#267F77DD`             | `#147F77DD`             |
| Surface.Pressed          | `#3D7F77DD`             | `#227F77DD`             |
| Surface.Field            | `#FF16161F`             | `#FFFFFFFF`             |
| Surface.Popup            | `#FF181824`             | `#FFF6F6FF`             |
| Surface.Track            | `#337F77DD`             | `#267F77DD`             |
| Surface.Thumb            | `#FF7F77DD`             | `#FF7F77DD`             |
| Text.Primary             | `#FFF2F0FF`             | `#FF16142B`             |
| Text.Secondary           | `#FFC5C0F0`             | `#FF4A4780`             |
| Text.Muted               | `#FF8B86B8`             | `#FF837FAB`             |
| Border.Subtle            | `#2E7F77DD`             | `#1F7F77DD`             |
| Border.Strong            | `#477F77DD`             | `#337F77DD`             |
| Border.Field             | `#577F77DD`             | `#447F77DD`             |
| Border.Dock              | `#387F77DD`             | `#2E7F77DD`             |
| Sheen stop0/stop1        | `#227F77DD`/`#007F77DD` | `#00FFFFFF`/`#00FFFFFF` |
| Shadow.Dock              | `#FF0B0B12`             | `#FF4A4780`             |
| Accent                   | `#FF37E5FF`             | `#FF6C33D9`             |
| Accent.Text              | `#FF001318`             | `#FFFFFFFF`             |
| Radius.Dock/Island/Popup | 10 / 10 / 8             | 10 / 10 / 8             |


### 4.6 Mac（macOS，黑/白玻璃 + 亮白描边、20px 大圆角、苹果蓝、淡玻璃高光）

| token | Dark | Light |
|---|---|---|
| Surface.Dock | `#CC1C1C1E` | `#CCF6F6F8` |
| Surface.Raised | `#F22C2C2E` | `#F2FFFFFF` |
| Surface.Sunken | `#FF101012` | `#FFE8E8EC` |
| Surface.Hover | `#24FFFFFF` | `#18000000` |
| Surface.Pressed | `#38FFFFFF` | `#26000000` |
| Surface.Field | `#FF232325` | `#FFFFFFFF` |
| Surface.Popup | `#FF272729` | `#FFFAFAFC` |
| Surface.Track | `#33FFFFFF` | `#22000000` |
| Surface.Thumb | `#FF5A5A5E` | `#FF9A9AA0` |
| Text.Primary | `#FFFFFFFF` | `#FF1D1D1F` |
| Text.Secondary | `#FFD8D8DC` | `#FF515154` |
| Text.Muted | `#FF98989E` | `#FF86868B` |
| Border.Subtle | `#1FFFFFFF` | `#1F000000` |
| Border.Strong | `#2EFFFFFF` | `#33000000` |
| Border.Field | `#3DFFFFFF` | `#40000000` |
| Border.Dock | `#45FFFFFF` | `#59FFFFFF` |
| Sheen stop0/stop1 | `#26FFFFFF`/`#00FFFFFF` | `#66FFFFFF`/`#00FFFFFF` |
| Shadow.Dock | `#FF000000` | `#FF3A3A3E` |
| Accent | `#FF0A84FF` | `#FF007AFF` |
| Accent.Text | `#FFFFFFFF` | `#FFFFFFFF` |
| Radius.Dock/Island/Popup | 20 / 19 / 12 | 20 / 19 / 12 |

### 4.7 Glass（玻璃拟态，重透明底 + 明显白描边、18px 圆角）

| token | Dark | Light |
|---|---|---|
| Surface.Dock | `#59000000` | `#66FFFFFF` |
| Surface.Raised | `#8C10101A` | `#A6FFFFFF` |
| Surface.Sunken | `#33000000` | `#44FFFFFF` |
| Surface.Hover | `#24FFFFFF` | `#26FFFFFF` |
| Surface.Pressed | `#3DFFFFFF` | `#40FFFFFF` |
| Surface.Field | `#8C141419` | `#A6FFFFFF` |
| Surface.Popup | `#9916161C` | `#B3FFFFFF` |
| Surface.Track | `#33FFFFFF` | `#33000000` |
| Surface.Thumb | `#FFB0B0B8` | `#FF8E8E96` |
| Text.Primary | `#FFF4F4F8` | `#FF14141A` |
| Text.Secondary | `#FFD0D0D8` | `#FF3A3A44` |
| Text.Muted | `#FF9A9AA4` | `#FF6E6E78` |
| Border.Subtle | `#2EFFFFFF` | `#40FFFFFF` |
| Border.Strong | `#47FFFFFF` | `#59FFFFFF` |
| Border.Field | `#5CFFFFFF` | `#73FFFFFF` |
| Border.Dock | `#66FFFFFF` | `#80FFFFFF` |
| Sheen stop0/stop1 | `#26FFFFFF`/`#00FFFFFF` | `#66FFFFFF`/`#00FFFFFF` |
| Shadow.Dock | `#FF101018` | `#FF2A2A34` |
| Accent | `#FF7CD4FF` | `#FF1F6FEB` |
| Accent.Text | `#FF001B33` | `#FFFFFFFF` |
| Radius.Dock/Island/Popup | 18 / 17 / 12 | 18 / 17 / 12 |

---

## 5. Rust 现状对照与差距

`src/ui/theme.rs` 已有同构机制：`Theme` struct（25 字段）、6 个 const（Calm/Glass2/M3 × 深浅）、`ALL` 数组 + `cur()/set_index()/index()/index_of()`（AtomicUsize），`config::bg_alpha()` 用 `settings::ui_alpha()` 覆写 alpha；`src/core/settings.rs` 已有 `theme` 键与设置页分组；`theme.rs` 有对比度/可辨性单测（可复用来守护新增皮肤）。

**字段映射（C# token → Rust `Theme` 字段）**

| C# token | Rust 字段 | 备注 |
|---|---|---|
| `Text.Primary` / `Secondary` / `Muted` | `text` / `text_body` / `text_dim` | 对应 |
| `Accent` | `accent` | 对应 |
| `Surface.Hover` | `hover` | 对应 |
| `Surface.Popup` / `Raised` | `panel_bg` | 对应 |
| `Border.Dock` / `Border.Strong` | `dock_edge` / `panel_border` | 近似 |
| `Radius.Dock` / `Radius.Popup` | `dock_radius` / `panel_radius` | 对应 |
| `Surface.Dock` | **无独立字段** | Rust 胶囊用 `pill_bg`；需确认 Dock 底板取哪个字段 |
| `Shadow.Dock` | `dock_glow`（语义不同） | 需新增真阴影字段 |

**C# 有、Rust `Theme` 缺的字段**（要移植需扩展 struct）：

`Surface.Field`、`Surface.Popup`（独立于 panel_bg）、`Surface.Track`、`Surface.Thumb`、`Surface.Sunken`、`Surface.Pressed`、`Surface.Widget`、`Border.Subtle`、`Border.Field`、`Accent.Text`、`Danger`/`Success`/`Warning`、`Sheen` 渐变两端 + offset、`Shadow.Dock`、`Radius.Island`。

**必须处理的语义差异**：

1. C# 是 **7 皮肤 × 深浅 = 14 套**（+ Orbit 2 套基础），Rust 目前是 6 个扁平 const（3 风格 × 2 明暗）。要对齐"皮肤与明暗正交"，可二选一：
   - **简单**：列 14 个 const（7×2），`Theme` 加 `skin` 字段；
   - **可扩展**：拆成"明暗基色 + 皮肤覆盖"两层，运行时合成（更贴近 C# 语义，但要改 `cur()`）。
2. C# 三档 alpha 覆写（Dock=`o`、Raised=`o+0.15`、Widget=1.0），Rust 目前 `bg_alpha()` 对所有底色统一乘一个 `ui_alpha`。需按 §1.1 分档实现，否则玻璃/扁平皮肤观感不到位。
3. 切皮肤自动套推荐透明度（§4.1）——Rust 的 `set_index` 目前不联动 alpha，需补。

---

## 6. 移植任务清单（建议顺序）

1. **扩展 `Theme` struct**：补齐 §5 缺失字段；加 `skin_key`/`recommended_alpha`。
2. **落地 14 套主题值**：把 §3 + §4 的数据写成 const（或运行时皮肤数据文件），深/浅各一份；`ALL` 注册、`index_of` 可查。
3. **分档 alpha**：按 §1.1 实现 Dock/Raised/Widget 三档覆写，替换/扩展 `config::bg_alpha`。
4. **Sheen 渐变**：`egui_soft` 光栅化阶段支持线性渐变填充（逐像素插值），横/竖方向按 Dock 锚位选择；基础主题 3 stop、皮肤 2 stop。
5. **阴影**：`Shadow.Dock` + `Size.DockShadow*` 在光栅化里画一圈 alpha 渐变投影（分层窗口无系统阴影）。
6. **联动与持久化**：切主题/皮肤联动推荐 alpha，`settings.rs` 增加 `skin` 键，设置页加皮肤下拉 + 透明度滑杆。
7. **测试**：扩展 `theme.rs` 单测覆盖全部 14 套的对比度与可辨性；加"切皮肤 → alpha 联动"断言。
8. **验收截图**：逐套皮肤出图，与 C# 参考图对照（C# 侧命令：`Orbit.UiShot out.png dock Dark skin:Mac`，可换 `Light` 与任意皮肤 Id）。

### 验收标准

- [ ] 7 套皮肤 × 深/浅共 14 套全部可切换，无缺色/无回落到错误主题。
- [ ] 切皮肤自动套推荐透明度，滑杆可再调；滑杆只改 alpha 不改皮肤。
- [ ] Dock 底板透明度 = 滑杆值，面板 = 滑杆+0.15，天气挂件恒不透明。
- [ ] Sheen 渐变随 Dock 锚位转向（下/上/左/右），方向与基础主题一致。
- [ ] 字体/图标在低透明度皮肤（Glass/Translucent）下仍清晰可读。
- [ ] 全部 `theme.rs` 单测通过（含新增皮肤）。

---

## 7. 已知限制（不要试图"修复"）

- **真毛玻璃模糊做不到**：C# 自己注释承认要放弃 `AllowsTransparency` 才有 Acrylic；Rust 分层窗口拿不到桌面像素。C# 的"玻璃拟态"本来就只是"半透明底 + 内高光 + 细亮边"模拟，Rust 等价复刻观感即可，不必追求真 blur。
- **尺寸 token 不随皮肤变**：`Sizes.xaml` 的约 60 个尺寸常量与皮肤无关，Rust 已有编译期尺寸常量，不用照搬。
- **控件表面不参与透明度**：`Surface.Field`/`Popup`/`Track`/`Thumb` 在低透明度下必须保持可读，这是 C# 刻意设计，移植时不要给它们套滑杆 alpha。
