// 不走控制台子系统：双击 exe 不会再弹出黑色 cmd 窗口（日志见 trace.rs）
#![windows_subsystem = "windows"]

//! 程序入口：初始化日志、解析参数并启动应用。

// 源码按职责分在 6 个子目录；#[path] 只改物理位置，模块名保持 crate 根级，
// 所有 `crate::xxx` 引用不受影响（见 docs/FILEMAP.md）。
// ── core：程序骨架与基础设施 ──────────────────────────────
#[path = "core/app.rs"] mod app;
#[path = "core/appmsg.rs"] mod appmsg;
#[path = "core/config.rs"] mod config;
#[path = "core/crash.rs"] mod crash;
#[path = "core/guard.rs"] mod guard;
#[path = "core/settings.rs"] mod settings;
#[path = "core/store.rs"] mod store;
#[path = "core/trace.rs"] mod trace;
#[path = "core/version.rs"] mod version;

// ── platform：Windows 外壳对接 ────────────────────────────
#[path = "platform/appicon.rs"] mod appicon;
#[path = "platform/flyout.rs"] mod flyout;
#[path = "platform/hide.rs"] mod hide;
#[path = "platform/hotkey.rs"] mod hotkey;
#[path = "platform/startmenu.rs"] mod startmenu;
#[path = "platform/syspanel.rs"] mod syspanel;
#[path = "platform/tray.rs"] mod tray;
#[path = "platform/traydetect.rs"] mod traydetect;
#[path = "platform/trayhost.rs"] mod trayhost;
#[path = "platform/traymsg.rs"] mod traymsg;
#[path = "platform/window.rs"] mod window;

// ── ui：渲染后端 / 主题 / 设置页 ──────────────────────────
#[path = "ui/dcomp.rs"] mod dcomp;
#[path = "ui/dockview.rs"] mod dockview;
#[path = "ui/egui_soft.rs"] mod egui_soft;
#[path = "ui/musicbarview.rs"] mod musicbarview;
#[path = "ui/panelview.rs"] mod panelview;
#[path = "ui/pillui.rs"] mod pillui;
#[path = "ui/render.rs"] mod render;
#[path = "ui/settingsui.rs"] mod settingsui;
#[path = "ui/theme.rs"] mod theme;
#[path = "ui/widgetbarview.rs"] mod widgetbarview;

// ── widgets：悬浮窗实体 ──────────────────────────────────
#[path = "widgets/banner.rs"] mod banner;
#[path = "widgets/dock.rs"] mod dock;
#[path = "widgets/mailview.rs"] mod mailview;
#[path = "widgets/musicbar.rs"] mod musicbar;
#[path = "widgets/panel.rs"] mod panel;
#[path = "widgets/weathercard.rs"] mod weathercard;
#[path = "widgets/widgetbar.rs"] mod widgetbar;

// ── data：数据层与后台采集 ────────────────────────────────
#[path = "data/clipboard.rs"] mod clipboard;
#[path = "data/clock.rs"] mod clock;
#[path = "data/lyric.rs"] mod lyric;
#[path = "data/mail.rs"] mod mail;
#[path = "data/music.rs"] mod music;
#[path = "data/notifycenter.rs"] mod notifycenter;
#[path = "data/usb.rs"] mod usb;
#[path = "data/weather.rs"] mod weather;
#[path = "data/wechatmsg.rs"] mod wechatmsg;
#[path = "data/wechatsnap.rs"] mod wechatsnap;
#[path = "data/wxhover.rs"] mod wxhover;

// ── utils：通用工具 ──────────────────────────────────────
#[path = "utils/json.rs"] mod json;
#[path = "utils/net.rs"] mod net;
#[path = "utils/notify.rs"] mod notify;
#[path = "utils/wintoast.rs"] mod wintoast;

fn main() {
    trace::init();
    // 尽早装原生异常捕获器：定位无 panic 日志的进程消失（AV/栈溢出/WinRT fail-fast）
    crash::install();
    let args: Vec<String> = std::env::args().collect();
    // 退出守护子进程：等父进程退出，异常退出时恢复任务栏并重启 explorer（见 guard.rs）
    if let Some(a) = args.iter().find(|a| a.starts_with("--guardian=")) {
        let pid: u32 = a.trim_start_matches("--guardian=").parse().unwrap_or(0);
        if pid != 0 {
            guard::run_guardian(pid);
        }
        return;
    }
    // 进程被强杀后任务栏会停在透明状态，这个开关用来手动恢复
    if args.iter().any(|a| a == "--restore-taskbar") {
        hide::force_restore();
        tlog!("已恢复系统任务栏");
        return;
    }
    // 设置页子进程：winit 不允许同一进程重建事件循环，所以设置页单独起一个进程，
    // 关闭时进程整个退出 → GL 上下文、字体图集、UI 内存全部归还；再打开就是新进程。
    // 必须在单实例互斥之前分支，否则会被当成"重复启动"直接退出。
    if args.iter().any(|a| a == "--settings-ui") {
        settingsui::run_child();
        return;
    }
    // 微信账号快照启动（桌面快捷方式入口）：恢复快照凭证 → 启动微信 → 退出。
    // 放在单实例互斥之前：orbit 主程序在不在跑都不影响（每次都独立执行一轮替换+启动）。
    // settings::init() 必须先调：wechat_path / wechat_data_dir 等自定义键都在 settings.txt 里，
    // 不加载的话自动探测/自定义路径全部失效（实测 bug：快捷方式启动报"找不到微信配置目录"）。
    if let Some(pos) = args.iter().position(|a| a == "--wechat-launch") {
        settings::init();
        match args.get(pos + 1) {
            Some(id) => match wechatsnap::launch(id) {
                Ok(()) => tlog!("[wechat-launch] 快照 {id} 启动完成"),
                Err(e) => {
                    tlog!("[wechat-launch] 快照 {id} 启动失败：{e}");
                    wechatsnap::error_popup(&format!("微信账号启动失败\n\n{e}"));
                }
            },
            None => tlog!("[wechat-launch] 缺少快照 ID 参数"),
        }
        return;
    }
    // 微信账号批量启动（多开桌面快捷方式入口）：逐个恢复凭证 → 启动微信 → 点「进入微信」。
    // 参数 = 逗号分隔的快照 ID，如 `--wechat-batch-launch id1,id2,id3`。
    if let Some(pos) = args.iter().position(|a| a == "--wechat-batch-launch") {
        settings::init();
        let ids: Vec<String> = args
            .get(pos + 1)
            .map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
            .unwrap_or_default();
        match wechatsnap::batch_launch(&ids) {
            Ok(()) => tlog!("[wechat-batch-launch] 批量启动完成：{} 个账号", ids.len()),
            Err(e) => {
                tlog!("[wechat-batch-launch] 批量启动失败：{e}");
                wechatsnap::error_popup(&format!("微信多开批量启动失败\n\n{e}"));
            }
        }
        return;
    }
    // 单实例互斥：已有 orbit 在跑就直接退出（守护子进程 / --restore-taskbar 不受影响）
    if guard::acquire_single_instance().is_err() {
        tlog!("orbit 已在运行，本次启动不重复拉起");
        return;
    }
    // 默认接管任务栏；--show-taskbar 保留原生任务栏（调试/临时用）
    let hide_taskbar = !args.iter().any(|a| a == "--show-taskbar");
    tlog!(
        "启动 orbit（hide_taskbar={hide_taskbar}，开机已运行 {}s，启动来源 {}）",
        guard::uptime_secs(),
        if guard::uptime_secs() < 180 { "疑似开机自启" } else { "手动/复活" }
    );
    app::run(hide_taskbar);
    tlog!("退出");
}
