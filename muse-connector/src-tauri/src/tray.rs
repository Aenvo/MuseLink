//! 托盘使用统一的应用图标；连接状态显示在提示和菜单中。
use crate::{
    Services,
    profile::Language,
    tunnel::{Health, TunnelStatus},
};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
struct TrayItems {
    toggle: MenuItem<tauri::Wry>,
    status: MenuItem<tauri::Wry>,
    show: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
    end_desktop: Option<MenuItem<tauri::Wry>>,
}
pub(crate) fn end_desktop_session(state: &crate::service::ServiceController) {
    if let Some(session) = state.computer_use.local_state() {
        let _ = state.computer_use.end(&session.session_id, None);
    }
}

pub fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "status", "", false, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "", true, None::<&str>)?;
    let show = MenuItem::with_id(app, "show", "", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "", true, None::<&str>)?;
    let end_desktop = crate::core::desktop_runtime::DesktopRuntime::supported()
        .then(|| MenuItem::with_id(app, "end-desktop", "", false, None::<&str>))
        .transpose()?;
    let menu = Menu::with_items(app, &[&status, &toggle, &show, &sep, &quit])?;
    if let Some(item) = &end_desktop {
        menu.insert(item, 2)?;
    }
    app.manage(TrayItems {
        toggle,
        status,
        show,
        quit,
        end_desktop,
    });
    TrayIconBuilder::with_id("main")
        .icon(tauri::include_image!("icons/32x32.png"))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "quit" => app.exit(0),
            "end-desktop" => {
                let state = app.state::<Services>();
                end_desktop_session(&state);
            }
            "toggle" => {
                let state = app.state::<Services>().inner().clone();
                tauri::async_runtime::spawn(async move {
                    let enable = !state.desktop_state().desired_enabled;
                    if let Err(e) = state.toggle(enable).await {
                        state.logs.runtime_entry("error", &e);
                    }
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    refresh(app);
    Ok(())
}
pub fn spawn_status_watcher(app: AppHandle, mut rx: tokio::sync::watch::Receiver<TunnelStatus>) {
    tauri::async_runtime::spawn(async move {
        while rx.changed().await.is_ok() {
            refresh(&app);
        }
    });
}
pub fn refresh(app: &AppHandle) {
    let state = app.state::<Services>();
    let language = state.desktop_state().language;
    let status = state.status();
    let health = health_label(&status.health, language);
    if let Some(tray) = app.tray_by_id("main") {
        let mut tooltip = format!("{} · {health}", language.product_name());
        let pending = state.pending_approval_count();
        if pending > 0 {
            tooltip.push('\n');
            tooltip.push_str(&match language {
                Language::Chinese => format!("待审批命令：{pending} 条"),
                Language::English => format!("Pending approvals: {pending}"),
                Language::Japanese => format!("承認待ちコマンド：{pending} 件"),
                Language::Korean => format!("승인 대기 명령: {pending}건"),
            });
        }
        let (grant_count, has_full) = state.active_timed_grant_summary();
        if grant_count > 0 {
            tooltip.push('\n');
            tooltip.push_str(if has_full {
                language.text(
                    "⚠ 高风险限时免审批进行中",
                    "⚠ High-risk full auto-approve active",
                    "⚠ 高リスク期限付き自動承認が有効",
                    "⚠ 고위험 시간 제한 자동 승인 활성 중",
                )
            } else {
                language.text(
                    "沙箱内限时免审批进行中",
                    "Sandbox timed auto-approve active",
                    "サンドボックス期限付き自動承認が有効",
                    "샌드박스 시간 제한 자동 승인 활성 중",
                )
            });
        }
        if language == Language::Chinese {
            tooltip.push('\n');
            tooltip.push_str(&status.note);
        }
        let _ = tray.set_tooltip(Some(tooltip));
    }
    let items = app.state::<TrayItems>();
    let _ = items.status.set_text(match language {
        Language::English => format!("Status: {health}"),
        Language::Japanese => format!("ステータス：{health}"),
        Language::Korean => format!("상태: {health}"),
        Language::Chinese => format!("状态：{health}"),
    });
    let _ = items.toggle.set_text(if status.enabled {
        language.text(
            "暂停连接",
            "Pause connection",
            "接続を一時停止",
            "연결 일시 중지",
        )
    } else {
        language.text("开启连接", "Start connection", "接続を開始", "연결 시작")
    });
    let _ = items.toggle.set_enabled(!matches!(
        status.health,
        Health::Starting | Health::Stopping
    ));
    let _ = items.show.set_text(language.text(
        "打开主窗口",
        "Open main window",
        "メインウィンドウを開く",
        "메인 창 열기",
    ));
    if let Some(item) = &items.end_desktop {
        let _ = item.set_text(language.text(
            "结束桌面协助",
            "End desktop assistance",
            "デスクトップ支援を終了",
            "데스크톱 지원 종료",
        ));
        let _ = item.set_enabled(state.computer_use.local_state().is_some());
    }
    let _ = items
        .quit
        .set_text(language.text("退出", "Quit", "終了", "종료"));
}

fn health_label(health: &Health, language: Language) -> &'static str {
    match health {
        Health::Up => language.text(
            "连接已配置",
            "Connection configured",
            "接続が設定済み",
            "연결 구성됨",
        ),
        Health::Degraded => {
            language.text("需要检查", "Needs attention", "確認が必要です", "확인 필요")
        }
        Health::Down => language.text(
            "文件服务异常",
            "File service error",
            "ファイルサービスエラー",
            "파일 서비스 오류",
        ),
        Health::Paused => language.text("本应用已暂停", "Paused", "一時停止済み", "일시 중지됨"),
        Health::Unknown => language.text("尚未探测", "Unchecked", "未確認", "확인 전"),
        Health::Starting => language.text("正在开启", "Starting", "開始中", "시작 중"),
        Health::Stopping => language.text("正在暂停", "Pausing", "一時停止中", "일시 중지 중"),
        Health::Conflict => language.text("端口冲突", "Port conflict", "ポートの競合", "포트 충돌"),
    }
}
pub fn show_main(app: &AppHandle) {
    let handle = app.clone();
    if let Err(error) = app.run_on_main_thread(move || {
        let Some(state) = handle.try_state::<Services>() else {
            return;
        };
        if state.exiting.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        if let Err(error) = open_main(&handle) {
            state
                .logs
                .runtime_entry("error", &format!("无法打开主窗口：{error}"));
        }
    }) && let Some(state) = app.try_state::<Services>()
    {
        state
            .logs
            .runtime_entry("error", &format!("无法调度主窗口：{error}"));
    }
}

pub(crate) fn open_main(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    let window = if let Some(window) = app.get_webview_window("main") {
        window
    } else {
        let config = app
            .config()
            .app
            .windows
            .iter()
            .find(|window| window.label == "main")
            .expect("main window is configured");
        tauri::WebviewWindowBuilder::from_config(app, config)?.build()?
    };
    let state = app.state::<Services>();
    let _ = window.set_title(&state.profile.window_title(state.desktop_state().language));
    window.unminimize()?;
    window.show()?;
    let _ = window.emit("desktop-visibility", true);
    let _ = window.set_focus();
    Ok(window)
}
