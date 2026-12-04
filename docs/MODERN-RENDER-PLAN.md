# Orbit 现代化渲染层 + UI 改造总规划

> **本文件是本次改造的唯一事实来源（Single Source of Truth）。**
> 每一次 AI 会话开始工作前，必须先完整读一遍本文件，再动手改任何代码。
> 用户原话要求："全程使用 ai 修改，制定好规划步骤要求等，防止 ai 改到后期忘记前面要求。"

---

## 0. 环境与分支约定（已完成，勿重复操作）

| 项 | 值 |
| --- | --- |
| 工作分支 | `main`（**所有改造都在 main 上做**） |
| 基线备份 | `backup/pre-modern-render`（冻结在 `1ff3006`，改造前状态，含原型文件） |
| 基线提交 | `1ff3006 chore: 保存 UI 改造前基线` |
| 远程仓库 | `git@github.com:MemoryCollection/Orbit-Rust.git` |
| git 注意 | 仓库 ownership 与当前用户 SID 不一致，所有 git 命令须加 `-c safe.directory=D:/DevTools/Repos/Orbit-Rust` |
| 构建注意 | PATH 无 cargo，用绝对路径 `/c/Users/wu/.cargo/bin/cargo.exe`；**每次代码改动后必须 `cargo build --release`**（用户铁律，仅 check 不够） |
| 用户屏幕 | 14 英寸 1920×1080 |

**回滚方式**：`git reset --hard 1ff3006`（先确认没误删有用改动），或对比 `backup/pre-modern-render` 分支。

---

## 1. 目标（要改成什么样）

把当前"分层窗口 + `UpdateLayeredWindow` + egui 软件光栅化"的渲染底座，整体迁移到：

```
WS_EX_NOREDIRECTIONBITMAP 窗口
  → DirectComposition 视觉树（D3D11 纹理 + SpriteVisual）
  → DWM 系统亚克力背景（DWMWA_SYSTEMBACKDROP_TYPE / AcrylicBlurBehind）
  → egui 软件光栅化继续负责 UI 内容（输出预乘 RGBA，上传为 D3D11 纹理）
```

**核心收益**：真正的系统级实时背景模糊（背后任意窗口都能透出），不再受分层窗口"拿不到背后像素"的限制；逐像素 alpha、圆角、鼠标穿透全部保留；egui 绘制逻辑零改动。

**UI 视觉目标**：全部悬浮组件按 `prototypes/desktop.html` 改；设置页按 `prototypes/settings.html` 改（详见阶段 5、6）。设计 token 来自 `prototypes/tokens.css`。

---

## 2. 铁律（不可协商，任何阶段都不得违反）

> 这些是用户已明确拍板或项目既有约束。**违反任何一条即视为该阶段未完成。**

1. **[品牌]** 保留 "Orbit" 品牌名。原型里的 "LuminaBar" 全部替换为 "Orbit"（包括标题栏、提示文案、注释里的示例）。
2. **[分组]** 设置页按原型改成 10 组：`常规 / 顶部胶囊 / 通知 / 天气 / 邮箱 / 剪贴板 / 日历待办 / Dock / 开始菜单 / 微信`，顺序与原型一致。
3. **[毛玻璃]** 采用 DWM 系统亚克力真模糊（不走"抓屏自模糊"、不走"壁纸模糊缓存"）。Win11 主用 `DWMWA_SYSTEMBACKDROP_TYPE`，Win10 fallback 用 `SetWindowCompositionAttribute(ACRYLICBLURBEHIND)`。
4. **[egui]** 保留 `egui_soft` 软件光栅化，**不引入 GL/OpenGL 上下文**到桌面层（省内存是既有设计目标）。渲染层只换"上屏"这一段。
5. **[架构]** 每个悬浮窗口都是 `WS_EX_NOREDIRECTIONBITMAP` + 自己的 DirectComposition Target/Visual；**不再使用 `WS_EX_LAYERED` + `UpdateLayeredWindow`**。
6. **[交互]** 保留全部现有交互语义：`WS_EX_NOACTIVATE`（不抢焦点）、`WS_EX_TOOLWINDOW`（不进 Alt+Tab）、置顶、鼠标穿透（`WS_EX_TRANSPARENT` / `WM_NCHITTEST`）、Dock 波浪放大 hit-test。
7. **[构建]** 每次代码改动后 `cargo build --release`，必须零错误。警告尽量清零。
8. **[版本]** 遵守项目版本规则：四段版本 `a.b.c.d`，前三段是整体十进制（VER_HEAD），第四段是构建号（无限、不进位）。当前 `2.1.4.0`；发布正式版时前三段 +1、第四段归零、同步 `version.txt`。**改造期间不要发布版本**。
9. **[子进程]** 设置页跑在独立子进程（`orbit.exe --settings-ui`），不要改成同进程。主进程↔子进程通过 `data/settings-runtime.txt` 快照 + `PostMessage` 通信，不要破坏。
10. **[文档]** `docs/FILEMAP.md` 的文件表格随源码新增/移动同步更新（项目铁律）。
11. **[增量]** 每完成一个阶段就 `git commit` 一次（即使该阶段只完成一半也要保住可回滚点），commit message 写清阶段号。
12. **[不猜]** 遇到需求歧义先问用户，不要自行假设后闷头改大段代码。

---

## 3. 目标架构细节

### 3.1 需要新增的 windows crate features（Cargo.toml）

```
"Win32_Graphics_DirectComposition",
"Win32_Graphics_Dxgi",
"Win32_Graphics_Dxgi_Common",
"Win32_Graphics_Direct3D11",
```

### 3.2 新建渲染底座模块 `src/ui/dcomp.rs`

封装一个 `DcompLayer` 结构，负责：

```
DCompositionCreateDevice → IDCompositionDevice
  → CreateTargetForHwnd(hwnd) → IDCompositionTarget
  → CreateVisual → IDCompositionVisual
  → D3D11CreateDevice → ID3D11Device / ID3D11DeviceContext
  → 创建 ID3D11Texture2D（DXGI_FORMAT_B8G8R8A8_UNORM）
  → IDXGISurface → device.CreateSurfaceFromDXGISurface → IDCompositionSurface
  → visual.SetContent(surface) → target.SetRoot(visual) → device.Commit()
```

**上屏流程**（替代 `render::present`）：

```
egui 预乘 RGBA bytes
  → 写入 ID3D11Texture2D 的 mapped subresource（注意 stride 与行序）
  → visual.SetContent / visual.SetOffset / SetSize
  → device.Commit()
```

`DcompLayer` 对外接口保持与现有 `render::present(hwnd, bgra, w, h)` 类似，方便各 widget 最小改动接入：

```rust
pub struct DcompLayer { /* device, target, visual, texture, surface ... */ }
impl DcompLayer {
    pub fn new(hwnd: HWND) -> Result<Self>;
    pub fn present(&mut self, bgra: &[u8], w: i32, h: i32) -> Result<()>;
    pub fn set_offset(&self, x: f32, y: f32) -> Result<()>;
    pub fn resize(&mut self, w: i32, h: i32) -> Result<()>;
}
```

**坑位提醒**：
- D3D11 纹理行序与 DIBSection 相反（D3D11 从上到下），`egui_soft` 输出行序要核对，必要时逐行翻转。
- 预乘 alpha 与 `DXGI_ALPHA_MODE_PREMULTIPLIED` 对应，不要二次预乘。
- `IDCompositionSurface` 的 `BeginDraw/EndDraw` 方案更简单但会有额外拷贝；优先直接更新 D3D11 纹理（map/unmap）。
- `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW)` 给亚克力；Mica 在主窗口才用，悬浮组件用 TransientWindow。
- 创建窗口时加 `WS_EX_NOREDIRECTIONBITMAP`，**去掉 `WS_EX_LAYERED`**；其余 `WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` 保留。
- `WM_NCHITTEST` / `WM_LBUTTONDOWN` 等消息处理不变。

### 3.3 受影响文件清单（迁移阶段）

| 文件 | 窗口 | 改法 |
| --- | --- | --- |
| `src/core/app.rs` | 胶囊 | `CreateWindowExW` 样式改 NCRB；`render()` 里换 `DcompLayer.present` |
| `src/widgets/dock.rs` | Dock | 同上（注意波浪放大 hit-test 不动） |
| `src/widgets/musicbar.rs` | 音乐条 | 同上 |
| `src/widgets/widgetbar.rs` | 模块条 | 同上 |
| `src/widgets/panel.rs` | 展开浮层 | 同上 |
| `src/widgets/banner.rs` | 通知横幅 | 同上 |
| `src/widgets/weathercard.rs` | 天气卡 | 同上（它是 WS_CHILD，注意父子关系） |
| `src/platform/startmenu.rs` | 开始菜单 | 同上 |
| `src/data/wxhover.rs` | 微信悬停预览 | 同上 |
| `src/widgets/mailview.rs` | 邮件阅读窗 | 已是普通 popup 窗，加 DWM 亚克力即可 |
| `src/ui/render.rs` | 公共 | 保留图标捕获/文本度量；`present()` 保留给未迁移窗口，全部迁完后删除 |
| `src/ui/egui_soft.rs` | 光栅化 | **不改绘制逻辑**，仅更新头注释（不再写"供分层窗口"） |

### 3.4 验证顺序（每个窗口迁移后都要做）

1. `cargo build --release` 零错误。
2. 实机：窗口能显示、圆角正确、背后窗口变化能看到实时模糊。
3. 实机：鼠标穿透正常（天气卡、Dock 空白处）、不抢焦点、Alt+Tab 里不出现。
4. 实机：拖动/缩放/多显示器 DPI 切换无错位。
5. 退出后无残影、无 D3D 设备泄漏。

---

## 4. 分阶段步骤

> 每阶段完成 = 代码改完 + `cargo build --release` 通过 + `git commit` + 更新本文件对应 checkbox。

### 阶段 A — 地基：DcompLayer 原型验证（先做，失败则调整方案）

- [ ] A1. Cargo.toml 加 `DirectComposition` / `Dxgi` / `Dxgi_Common` / `Direct3D11` features。
- [x] A1. Cargo.toml 加 `DirectComposition` / `Dxgi` / `Dxgi_Common` / `Direct3D` / `Direct3D11` features（已加，Direct3D 为 D3D_DRIVER_TYPE 所需）。
- [x] A2. 新建 `src/ui/dcomp.rs`，实现 `DcompLayer::attach / present / resize`。
  - **实现选择（2026-12-04 修正）**：`dcomp.CreateSurface(w, h, BGRA8, PREMULTIPLIED)` → `visual.SetContent(surface as IDCompositionSurface)` → 每帧 `surface.BeginDraw::<IDXGISurface>()` → `cast::<ID3D11Texture2D>()` → `Map(WRITE_DISCARD)` 逐行写 BGRA → `Unmap` → `EndDraw` → `Commit`。
  - **踩坑 1**：首版用"自建 D3D11 纹理 + `SetContent(texture as IUnknown)`"，实机 `attach` 每帧报 `E_INVALIDARG (0x80070057)`，NCRB 窗口不显示任何内容（看不见音乐条）。查微软文档确认 `SetContent` 只接受 `IDCompositionSurface` / `IDXGISwapChain1` / `CreateSurfaceFromHandle` 包装对象，**不接受裸 D3D11 纹理**。已改为 `CreateSurface` 路径。`attach` 每一步都加了 `[dcomp] xxx 失败` 日志，以后出错能直接看是哪一步。
  - **踩坑 2**：改成每帧按当前尺寸 `CreateSurface` + `SetContent` 后，音乐条显示成一块浅灰（DWM 亚克力背景上无内容）。日志每帧 `Commit` 报 `DCOMPOSITION_ERROR_SURFACE_BEING_RENDERED`——歌词滚动使宽度每帧变，旧 surface 还在被 DWM 合成就被替换。**修复**：surface 容量固定为窗口最大可能尺寸（音乐条用 `LYRIC_MAX_W × scale`），content 生命周期内不替换；`present` 每帧整行清零后只写实际宽度，超出容量裁剪。`DcompLayer::attach(hwnd, cap_w, cap_h)` 的 cap 参数语义即最大尺寸，不再有 `resize`。
  - `CreateTargetForHwnd` 的 `topmost` 用 `true`（NCRB 窗口没有重定向位图，视觉树必须放最上层）。
- [x] A3. 在 `main.rs` 加模块声明。
- [x] A4. 试点窗口：**音乐条**（原计划是天气卡，但天气卡是挂 WorkerW 的 WS_CHILD 且只画字不画底板，DWM 系统背景对桌面子窗口不生效，改不了。音乐条是顶层 popup + 半透明底板 + 独立 hit-test，更合适）。窗口样式改 NCRB，接 DcompLayer，设 `DWMWA_SYSTEMBACKDROP_TYPE=DWMSBT_TRANSIENTWINDOW`。
- [ ] A5. **实机验证（待用户执行）**：真模糊可见、圆角正常、鼠标穿透正常（只有封面圆接鼠标）、无闪烁、无残影。
- [ ] A6. 提交：`feat(stage-A): DirectComposition 渲染底座原型验证`（代码已就绪，待 A5 通过后提交）。
- **验收门槛**：A5 全部通过才继续；若不通过，记录原因并回到第 2 节铁律 3 与用户重新确认，不要硬推。

**阶段 A 编译状态**：`cargo build --release` 通过，零警告（2026-12-04）。

### 阶段 B — 全量窗口迁移

- [ ] B1. 胶囊（`app.rs`）
- [ ] B2. Dock（`dock.rs`）
- [ ] B3. 展开浮层（`panel.rs`）
- [ ] B4. 音乐条（`musicbar.rs`）
- [ ] B5. 模块条（`widgetbar.rs`）
- [ ] B6. 通知横幅（`banner.rs`）
- [ ] B7. 开始菜单（`startmenu.rs`）
- [ ] B8. 微信悬停预览（`wxhover.rs`）
- [ ] B9. 邮件阅读窗（`mailview.rs`，加 DWM 亚克力）
- [ ] B10. 全部迁完后删除 `render::present` 与 `WS_EX_LAYERED` 残留，更新 `egui_soft` 头注释。
- [ ] B11. 提交：`feat(stage-B): 全量窗口迁移到 DirectComposition + DWM 亚克力`。
- **验收门槛**：所有窗口显示正常；Alt+Tab / 焦点 / 穿透 / 波浪放大逐项回归。

### 阶段 C — 设计 token 落地

- [ ] C1. 新建 `src/ui/tokens.rs`，把 `prototypes/tokens.css` 的值翻译成 Rust 常量/结构：颜色（accent/danger/success/warning、text×3、surface×6、border×3）、圆角（6/9/13/18/999）、间距（4/8/12/16/24/32）、字号（10~32）、阴影、缓动（240/140/420ms + 两条 cubic-bezier）。
- [ ] C2. `theme.rs` 的 7 套皮肤与明暗模式对齐到 token 命名，保留皮肤切换能力。
- [ ] C3. `config.rs` 的尺寸常量（PILL_H=44、TOP_MARGIN=6 等）按原型调整：胶囊 padding 8/16、时间 17px、日期 11.5px、Dock 图标 46px、Dock 圆角 18px 等。
- [ ] C4. 提交：`feat(stage-C): 设计 token 层与主题对齐`。
- **验收门槛**：`theme.rs` / `config.rs` 不再有散落的魔数；换肤仍能正常工作。

### 阶段 D — 桌面层 UI 按原型改

- [ ] D1. 胶囊：浮动/刘海双形态、mod 图标渐变底（天气黄/邮件蓝/剪贴板紫/日历绿）、时钟 17px + 日期 11.5px、caret 翻转。
- [ ] D2. 浮层：pop-head（标题 13px + 说明 11px + ✕）、锚定"颈部"、四种浮层（日历待办 / 逐时天气 / 邮件列表+正文 / 剪贴板）按原型重排。
- [ ] D3. 天气卡：190px 宽、34px 温度、顶部/底部信息条。
- [ ] D4. 音乐条：旋转封面、双行歌词；浮层打开时淡出。
- [ ] D5. 横幅：282px 宽、图标圆角 10px、滑入/划出动画。
- [ ] D6. Dock：底板/图标圆角、托盘图标同尺寸、返回桌面细条、波浪放大算法沿用（原型 JS 已给出参数：BASE=46, K=0.95, R=170）。
- [ ] D7. 开始菜单：搜索框 + 用户头像、已固定网格、建议网格、底栏。
- [ ] D8. 右键菜单：Dock / 桌面两级菜单 + 子菜单，按原型项。
- [ ] D9. 提交：`feat(stage-D): 桌面层 UI 对齐设计原型`。
- **验收门槛**：与 `prototypes/desktop.html` 逐组件对照，样式、间距、字号一致。

### 阶段 E — 设置页改造（独立子进程）

- [ ] E1. 窗口 1120×740、圆角 18；标题栏 brand mark + "Orbit 设置" + 主题切换 + 最小化 + 关闭。
- [ ] E2. 侧栏 208px、10 组导航（带图标）、底部更新点；内容区标题 + 描述 + 卡片式分组（card-title + row 主副标题 + 右侧控件）。
- [ ] E3. 控件换原型形态：药丸开关、分段选择、滑杆+数值、下拉、色板、chips、时钟预览；底部 60px footbar（提示 + 还原 + 应用）。
- [ ] E4. 新增"日历待办"组设置项（数据源/默认视图/同步间隔/周一起点等）、以及原型里有但当前缺失的项（接管桌面右键、传感器占位、快捷方式 @admin 等）。
  - **注意**：部分原型设置项当前程序无对应实现。按用户已确认"连分组一起改"，UI 先做出来；功能缺口在阶段 F 逐个补，或明确标注"规划中"。
- [ ] E5. 设置页加 DWM 亚克力（`DwmSetWindowAttribute`），`clear_color` alpha 降低。
- [ ] E6. 提交：`feat(stage-E): 设置页 UI 对齐设计原型`。
- **验收门槛**：与 `prototypes/settings.html` 对照；10 组齐全；子进程通信/应用/还原/检查更新全部正常。

### 阶段 F — 动效、功能补齐与收尾

- [ ] F1. 统一缓动：240ms / 140ms + `cubic-bezier(0.22,1,0.36,1)` / `cubic-bezier(0.34,1.56,0.64,1)`。
- [ ] F2. 浮层弹出动画、横幅滑入、Dock 回弹、音乐条淡出。
- [ ] F3. 补齐阶段 E 里缺的功能项（逐个确认，不要一次性大改）。
- [ ] F4. 更新 `docs/FILEMAP.md`（新增 `dcomp.rs`、`tokens.rs`）。
- [ ] F5. 全量回归 + `cargo build --release` + 提交：`feat(stage-F): 动效统一与功能收尾`。

---

## 5. 上下文恢复协议（防止 AI 改到后期忘记要求）

**每次 AI 会话开始，必须按顺序做这 4 步：**

1. 读本文件 `docs/MODERN-RENDER-PLAN.md` 全文。
2. 读 `.workbuddy/memory/MEMORY.md`（项目长期备忘，含版本规则等）。
3. `git -c safe.directory=... status --short` + `git log --oneline -3`，确认当前在哪一阶段、有没有未提交改动。
4. 对照第 4 节 checkbox，向用户复述"当前进度 + 本次要做哪一步"，等确认再动手。

**每次提交前自检清单：**

- [ ] 第 2 节 12 条铁律逐条过一遍，特别是品牌名、10 组、DWM 亚克力、egui 不改绘制、版本不动。
- [ ] `cargo build --release` 通过。
- [ ] 本文件对应 checkbox 已勾选。
- [ ] 没有把 `backup/pre-modern-render` 基线分支的内容误覆盖。

**遇到以下是"需求歧义"，必须先问用户，不要自行决定：**
- 原型里有、当前程序没对应功能的设置项，是做空壳还是补真功能。
- 某个视觉细节原型与现有实现冲突（如天气卡 WS_CHILD 的父子关系）。
- DWM 亚克力在实机上表现异常（失焦变纯色、省电模式停用等）。

---

## 6. 风险登记册

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| DWM 亚克力在非激活窗口退化 | 模糊失效 | 阶段 A 实机验证；若失败回第 2 节铁律 3 与用户重议 |
| D3D11 纹理行序与 egui 预乘 RGBA 不一致 | 画面上下颠倒/颜色错 | 对照 `egui_soft` 输出逐行核对，必要时翻转 |
| `WS_EX_NOREDIRECTIONBITMAP` 与 `WS_EX_TRANSPARENT` 组合的 hit-test | 鼠标穿透失效 | 逐窗口实测；必要时改 `WM_NCHITTEST` 返回 HTTRANSPARENT |
| 设置页子进程 + DWM 亚克力 | 窗口合成冲突 | 单独验证；eframe 需 `with_transparent(true)` |
| 多窗口多 D3D11 设备显存占用 | 内存上升 | 共享一个 ID3D11Device，各窗口独立 swap/texture |
| 原型"日历待办"整组无后端 | 空壳或报错 | 先 UI 占位，功能留阶段 F 补 |

---

## 7. 进度记录

| 日期 | 阶段 | 状态 |
| --- | --- | --- |
| 2026-12-04 | 准备 | 基线提交 `1ff3006`，备份分支 `backup/pre-modern-render`，main 待改造 |
| 2026-12-04 | A | 实机两轮失败已修：① `SetContent` 传裸纹理 → E_INVALIDARG；② 每帧换 surface → SURFACE_BEING_RENDERED，白块。已改固定容量 surface；编译通过零警告；**待用户重新实机验证 A5** |
| — | B | 未开始 |
| — | C | 未开始 |
| — | D | 未开始 |
| — | E | 未开始 |
| — | F | 未开始 |
