use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::models::{AppStateSnapshot, TrayStatus};

pub const TRAY_ID: &str = "o-o-main-tray";

fn blend_pixel(buf: &mut [u8], size: usize, x: i32, y: i32, r: u8, g: u8, b: u8, a: f32) {
    if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 || a <= 0.0 {
        return;
    }
    let idx = ((y as usize) * size + (x as usize)) * 4;
    let oa = (buf[idx + 3] as f32) / 255.0;
    let na = a + oa * (1.0 - a);
    if na <= 0.0 {
        return;
    }
    buf[idx] = (((r as f32) * a + (buf[idx] as f32) * oa * (1.0 - a)) / na).clamp(0.0, 255.0) as u8;
    buf[idx + 1] =
        (((g as f32) * a + (buf[idx + 1] as f32) * oa * (1.0 - a)) / na).clamp(0.0, 255.0) as u8;
    buf[idx + 2] =
        (((b as f32) * a + (buf[idx + 2] as f32) * oa * (1.0 - a)) / na).clamp(0.0, 255.0) as u8;
    buf[idx + 3] = (na * 255.0).clamp(0.0, 255.0) as u8;
}

fn draw_circle(buf: &mut [u8], size: usize, cx: f32, cy: f32, rad: f32, color: (u8, u8, u8)) {
    let x0 = (cx - rad - 1.5).floor() as i32;
    let x1 = (cx + rad + 1.5).ceil() as i32;
    let y0 = (cy - rad - 1.5).floor() as i32;
    let y1 = (cy + rad + 1.5).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let a = (rad - d + 0.65).clamp(0.0, 1.0);
            if a > 0.0 {
                blend_pixel(buf, size, x, y, color.0, color.1, color.2, a);
            }
        }
    }
}

fn draw_rect(buf: &mut [u8], size: usize, x0: f32, y0: f32, x1: f32, y1: f32, color: (u8, u8, u8)) {
    for y in (y0.floor() as i32)..=(y1.ceil() as i32) {
        for x in (x0.floor() as i32)..=(x1.ceil() as i32) {
            if (x as f32) >= x0 && (x as f32) <= x1 && (y as f32) >= y0 && (y as f32) <= y1 {
                blend_pixel(buf, size, x, y, color.0, color.1, color.2, 1.0);
            }
        }
    }
}

/// Renders a crisp 32x32 RGBA O!o! eye icon reflecting the current TrayStatus & blink phase.
pub fn render_tray_icon(status: TrayStatus, blink_frame: bool) -> Image<'static> {
    let size: usize = 32;
    let mut buf = vec![0u8; size * size * 4];
    let s = size as f32;

    // Background squircle
    let bg_color = match (status, blink_frame) {
        (TrayStatus::Vip, true) => (225, 29, 72),    // vivid rose pulse
        (TrayStatus::Vip, false) => (38, 22, 46),    // dark berry
        (TrayStatus::Unread, true) => (29, 78, 137), // bright cobalt
        (TrayStatus::Unread, false) => (24, 34, 58), // deep navy
        (TrayStatus::Snoozed, _) => (42, 46, 56),    // muted slate
        (TrayStatus::Idle, _) => (26, 30, 44),       // calm dark slate
    };

    let cx = s / 2.0;
    let cy = s / 2.0;
    let r_bg = s * 0.47;
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f32 + 0.5 - cx) / r_bg;
            let ny = (y as f32 + 0.5 - cy) / r_bg;
            let d = (nx.abs().powi(4) + ny.abs().powi(4)).powf(0.25);
            let a = ((1.0 - d) * r_bg * 0.75 + 0.5).clamp(0.0, 1.0);
            if a > 0.0 {
                blend_pixel(&mut buf, size, x as i32, y as i32, bg_color.0, bg_color.1, bg_color.2, a);
            }
        }
    }

    match status {
        TrayStatus::Idle => {
            // Calm relaxed o o eyes
            draw_circle(&mut buf, size, s * 0.34, s * 0.54, s * 0.16, (186, 198, 218));
            draw_circle(&mut buf, size, s * 0.34, s * 0.55, s * 0.075, (24, 30, 44));
            draw_circle(&mut buf, size, s * 0.68, s * 0.56, s * 0.125, (186, 198, 218));
            draw_circle(&mut buf, size, s * 0.68, s * 0.57, s * 0.06, (24, 30, 44));
        }
        TrayStatus::Snoozed => {
            // Sleepy closed eye bars `- -` + soft indigo moon dot
            draw_rect(&mut buf, size, s * 0.19, s * 0.52, s * 0.45, s * 0.59, (148, 163, 184));
            draw_rect(&mut buf, size, s * 0.57, s * 0.53, s * 0.80, s * 0.59, (148, 163, 184));
            draw_circle(&mut buf, size, s * 0.78, s * 0.25, s * 0.11, (129, 140, 248));
        }
        TrayStatus::Unread => {
            // Awake O!o eyes + amber alert badge
            draw_circle(&mut buf, size, s * 0.33, s * 0.53, s * 0.19, (248, 250, 252));
            draw_circle(&mut buf, size, s * 0.35, s * 0.53, s * 0.09, (15, 23, 42));
            draw_circle(&mut buf, size, s * 0.68, s * 0.57, s * 0.14, (248, 250, 252));
            draw_circle(&mut buf, size, s * 0.66, s * 0.57, s * 0.065, (15, 23, 42));
            let dot = if blink_frame { (251, 191, 36) } else { (245, 158, 11) };
            draw_circle(&mut buf, size, s * 0.79, s * 0.24, s * 0.135, dot);
        }
        TrayStatus::Vip => {
            // Wide alert O!o! eyes + bright coral exclamation dot
            draw_circle(&mut buf, size, s * 0.32, s * 0.53, s * 0.21, (255, 255, 255));
            draw_circle(&mut buf, size, s * 0.34, s * 0.52, s * 0.10, (15, 23, 42));
            draw_circle(&mut buf, size, s * 0.68, s * 0.56, s * 0.15, (255, 255, 255));
            draw_circle(&mut buf, size, s * 0.66, s * 0.55, s * 0.075, (15, 23, 42));
            let dot = if blink_frame { (253, 224, 71) } else { (244, 63, 94) };
            draw_circle(&mut buf, size, s * 0.79, s * 0.24, s * 0.15, dot);
            draw_circle(&mut buf, size, s * 0.79, s * 0.24, s * 0.055, (255, 255, 255));
        }
    }

    Image::new_owned(buf, size as u32, size as u32)
}

pub fn build_tooltip(snapshot: &AppStateSnapshot) -> String {
    let lang = snapshot.config.preferences.language;
    match snapshot.tray_status {
        TrayStatus::Snoozed => {
            if snapshot.config.preferences.notifications_paused {
                lang.text(
                    "O!o! — Notifications disabled",
                    "O!o! — Сповіщення вимкнено",
                    "O!o! — Notifications désactivées",
                    "O!o! — Уведомления отключены",
                ).to_string()
            } else if let Some(until) = snapshot.config.preferences.snooze_until {
                let rem_min = ((until - chrono::Utc::now().timestamp_millis()).max(0) + 59_999) / 60_000;
                let unread_part = if snapshot.summary.total_unread > 0 {
                    local_format!(lang, " | Unread: {}",
                " · Непрочитаних: {}", " · Non lus : {}", " | Непрочитанных: {}", snapshot.summary.total_unread)
                } else {
                    String::new()
                };
                local_format!(lang, "O!o! — Quiet timer ({rem_min}m left){unread_part}",
                "O!o! — Пауза ({rem_min} хв){unread_part}", "O!o! — Pause ({rem_min} min){unread_part}", "O!o! — Тихий режим ({rem_min} мин){unread_part}")
            } else {
                lang.text("O!o! — Paused", "O!o! — Пауза", "O!o! — En pause", "O!o! — Пауза").to_string()
            }
        }
        TrayStatus::Idle => {
            if snapshot.summary.total_unread > 0 {
                local_format!(lang, "O!o! — Unread: {}",
                "O!o! — Непрочитаних: {}", "O!o! — Non lus : {}", "O!o! — Непрочитанных: {}", snapshot.summary.total_unread)
            } else {
                lang.text("O!o! — All caught up", "O!o! — Усе прочитано", "O!o! — Tout est lu", "O!o! — Всё прочитано").to_string()
            }
        }
        TrayStatus::Vip => {
            let vip_sender = snapshot
                .items
                .iter()
                .find(|i| i.is_vip && i.should_notify && !i.acknowledged)
                .map(|i| format!("{} ({})", i.sender, i.messenger.display_name()));
            if let Some(who) = vip_sender {
                local_format!(lang, "O!o! — ★ VIP: {who} | Total: {}",
                "O!o! — ★ VIP: {who} · Усього: {}", "O!o! — ★ VIP : {who} · Total : {}", "O!o! — ★ VIP: {who} | Всего: {}", snapshot.summary.total_unread)
            } else {
                local_format!(lang, "O!o! — ★ VIP unread: {}",
                "O!o! — ★ VIP непрочитаних: {}", "O!o! — ★ VIP non lus : {}", "O!o! — ★ VIP непрочитанных: {}", snapshot.summary.vip_unread)
            }
        }
        TrayStatus::Unread => {
            let mut parts: Vec<String> = Vec::new();
            for (k, v) in &snapshot.summary.by_messenger {
                if *v > 0 {
                    parts.push(format!("{k}: {v}"));
                }
            }
            local_format!(lang, "O!o! — Unread: {} ({})",
                "O!o! — Непрочитаних: {} ({})", "O!o! — Non lus : {} ({})", "O!o! — Непрочитанных: {} ({})", snapshot.summary.total_unread, parts.join(", "))
        }
    }
}

fn reveal_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let _ = window.unminimize();
    window.show()?;
    window.set_focus()
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = reveal_window(&win);
    }
}

fn about_label(lang: crate::models::Language) -> &'static str {
    lang.text("About", "Про програму", "À propos", "О программе")
}

fn create_about_window(app: &AppHandle) -> tauri::Result<()> {
    let url = WebviewUrl::App("index.html?view=about".into());
    let label = about_label(crate::models::ui_language());
    let mut builder = WebviewWindowBuilder::new(app, "about", url)
        .title(format!("O!o! — {label}"))
        .inner_size(368.0, 248.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center()
        .visible(false)
        .focused(false);
    // WebView2 shares one browser process per profile. Its startup arguments must match.
    if let Some(args) = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .and_then(|window| window.additional_browser_args.as_deref())
    {
        builder = builder.additional_browser_args(args);
    }
    let window = builder.build()?;
    reveal_window(&window)
}

pub fn show_about_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("about") {
        let _ = reveal_window(&window);
        return;
    }
    // WebView2 creation must run outside the Windows menu callback.
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = create_about_window(&app) {
            eprintln!("Unable to open About: {err}");
        }
    });
}

pub fn build_tray_menu(app: &AppHandle, lang: crate::models::Language) -> tauri::Result<Menu<tauri::Wry>> {
    let open_item = MenuItem::with_id(
        app,
        "open",
        lang.text("Settings", "Налаштування", "Paramètres", "Настройки"),
        true,
        None::<&str>,
    )?;
    let refresh_item = MenuItem::with_id(
        app,
        "refresh",
        lang.text("Check now", "Перевірити зараз", "Vérifier maintenant", "Проверить сейчас"),
        true,
        None::<&str>,
    )?;
    let read_all_item = MenuItem::with_id(
        app,
        "read_all",
        lang.text("Mark all read", "Позначити всі як прочитані", "Tout marquer comme lu", "Прочитано всё"),
        true,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let snooze30_item = MenuItem::with_id(
        app,
        "snooze_30",
        lang.text("Pause 30 min", "Пауза на 30 хв", "Pause de 30 min", "Пауза 30 мин"),
        true,
        None::<&str>,
    )?;
    let pause_forever_item = MenuItem::with_id(
        app,
        "pause_forever",
        lang.text("Disable permanently", "Вимкнути безстроково", "Désactiver sans limite", "Отключить навсегда"),
        true,
        None::<&str>,
    )?;
    let resume_item = MenuItem::with_id(
        app,
        "snooze_off",
        lang.text("Enable notifications", "Увімкнути сповіщення", "Réactiver les alertes", "Включить уведомления"),
        true,
        None::<&str>,
    )?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let about_item = MenuItem::with_id(app, "about", about_label(lang), true, None::<&str>)?;
    let quit_item = MenuItem::with_id(
        app,
        "quit",
        lang.text("Quit", "Вихід", "Quitter", "Выход"),
        true,
        None::<&str>,
    )?;

    Menu::with_items(
        app,
        &[
            &open_item,
            &refresh_item,
            &read_all_item,
            &sep1,
            &snooze30_item,
            &pause_forever_item,
            &resume_item,
            &sep2,
            &about_item,
            &quit_item,
        ],
    )
}

fn localize_titles(app: &AppHandle, lang: crate::models::Language) {
    if let Some(win) = app.get_webview_window("about") {
        let _ = win.set_title(&format!("O!o! — {}", about_label(lang)));
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_title(lang.text("O!o! — Settings", "O!o! — Налаштування", "O!o! — Paramètres", "O!o! — Настройки"));
    }
}

pub fn update_tray_menu_language(app: &AppHandle, lang: crate::models::Language) {
    localize_titles(app, lang);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(menu) = build_tray_menu(app, lang) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

pub fn setup_tray<F>(
    app: &AppHandle,
    initial_snapshot: &AppStateSnapshot,
    on_action: F,
) -> tauri::Result<TrayIcon>
where
    F: Fn(&AppHandle, &str) + Send + Sync + 'static,
{
    let lang = initial_snapshot.config.preferences.language;
    localize_titles(app, lang);
    let menu = build_tray_menu(app, lang)?;

    let icon = render_tray_icon(initial_snapshot.tray_status, false);
    let tooltip = build_tooltip(initial_snapshot);

    let on_action_arc = std::sync::Arc::new(on_action);
    let on_left = std::sync::Arc::clone(&on_action_arc);

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(&tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                on_left(tray.app_handle(), "tray_left_click");
            }
        })
        .on_menu_event(move |app, event| {
            on_action_arc(app, event.id.as_ref());
        })
        .build(app)
}

pub fn update_tray_visuals(app: &AppHandle, snapshot: &AppStateSnapshot, blink_frame: bool) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let icon = render_tray_icon(snapshot.tray_status, blink_frame);
        let _ = tray.set_icon(Some(icon));
        let tooltip = build_tooltip(snapshot);
        let _ = tray.set_tooltip(Some(&tooltip));
    }
}
