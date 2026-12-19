use chrono::Utc;
use quick_xml::events::Event as XmlEvent;
use quick_xml::Reader;
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use sysinfo::{ProcessesToUpdate, System};

static DETECTED_STORE_AUMIDS: OnceLock<Mutex<HashMap<MessengerId, String>>> = OnceLock::new();

fn remember_store_aumid(messenger: MessengerId, primary_id: &str) {
    // Store/MSIX AUMIDs have `<PackageFamilyName>!<AppId>` (skip Phone Link & updater helpers)
    let low = primary_id.to_lowercase();
    if !primary_id.contains('!')
        || low.contains("yourphone")
        || low.contains("update")
        || low.contains("autostarter")
        || low.contains("remotemodule")
    {
        return;
    }
    let map = DETECTED_STORE_AUMIDS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        guard.entry(messenger).or_insert_with(|| primary_id.to_string());
    }
}

fn get_detected_store_aumid(messenger: MessengerId) -> Option<String> {
    let map = DETECTED_STORE_AUMIDS.get_or_init(|| Mutex::new(HashMap::new()));
    map.lock().ok().and_then(|g| g.get(&messenger).cloned())
}

use crate::models::{MessengerId, RawNotificationEvent, SourceKind};
use crate::platform::OsScanOutput;

const WINDOWS_TO_UNIX_EPOCH_MS: i64 = 11_644_473_600_000;

/// Converts Windows FILETIME (100ns ticks since 1601-01-01 UTC) to Unix epoch milliseconds.
/// Returns 0 if missing/invalid so callers don't synthesize a shifting clock timestamp every poll.
pub fn filetime_to_unix_ms(filetime: i64) -> i64 {
    if filetime <= 0 {
        return 0;
    }
    let ms = (filetime / 10_000) - WINDOWS_TO_UNIX_EPOCH_MS;
    if ms < 946_684_800_000 {
        0
    } else {
        ms
    }
}

/// Converts Unix epoch milliseconds to Windows FILETIME (100ns ticks since 1601-01-01 UTC).
pub fn unix_ms_to_filetime(unix_ms: i64) -> i64 {
    (unix_ms + WINDOWS_TO_UNIX_EPOCH_MS).saturating_mul(10_000)
}

pub fn is_browser_handler(primary_id: &str) -> bool {
    let pid = primary_id.to_lowercase();
    pid == "chrome"
        || pid == "msedge"
        || pid.contains("microsoftedge")
        || pid.contains("firefoxtoast")
        || pid.contains("brave")
        || pid.contains("opera")
        || pid.contains("vivaldi")
}

/// Extracts only safe origin/attribution metadata from Toast XML (`<toast launch="...">` and
/// `<text placement="attribution">...</text>`), intentionally ignoring message body text
/// so random browser notifications mentioning "telegram"/"whatsapp" never false-positive.
fn extract_browser_origin_hints(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut hints = Vec::new();
    let mut in_attribution = false;
    let mut attr_buf = String::new();

    loop {
        match reader.read_event() {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"toast") {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref().eq_ignore_ascii_case(b"launch") {
                            if let Ok(v) = attr.unescape_value() {
                                let clean = v.trim();
                                if !clean.is_empty() {
                                    hints.push(clean.to_string());
                                }
                            }
                        }
                    }
                } else if e.name().as_ref().eq_ignore_ascii_case(b"text") {
                    let is_attr = e.attributes().flatten().any(|attr| {
                        attr.key.as_ref().eq_ignore_ascii_case(b"placement")
                            && attr
                                .unescape_value()
                                .map(|v| v.eq_ignore_ascii_case("attribution"))
                                .unwrap_or(false)
                    });
                    if is_attr {
                        in_attribution = true;
                        attr_buf.clear();
                    }
                }
            }
            Ok(XmlEvent::Text(e)) => {
                if in_attribution {
                    if let Ok(t) = e.unescape() {
                        attr_buf.push_str(&t);
                    }
                }
            }
            Ok(XmlEvent::CData(e)) => {
                if in_attribution {
                    if let Ok(t) = std::str::from_utf8(e.as_ref()) {
                        attr_buf.push_str(t);
                    }
                }
            }
            Ok(XmlEvent::End(e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"text") && in_attribution {
                    let clean = attr_buf.trim();
                    if !clean.is_empty() {
                        hints.push(clean.to_string());
                    }
                    in_attribution = false;
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    hints
}

fn classify_browser_origin(origin_hint: &str) -> Option<MessengerId> {
    let low = origin_hint.to_lowercase();
    if low.contains("mail.google.com") || low.contains("gmail.com") || low == "gmail" {
        return Some(MessengerId::Gmail);
    }
    if low.contains("web.whatsapp.com") || low.contains("whatsapp.com") {
        return Some(MessengerId::Whatsapp);
    }
    if low.contains("web.telegram.org") || low.contains("telegram.org") {
        return Some(MessengerId::Telegram);
    }
    if low.contains("teams.microsoft.com")
        || low.contains("teams.live.com")
        || low.contains("teams.cloud.microsoft")
        || low.contains("microsoft teams")
    {
        return Some(MessengerId::Teams);
    }
    None
}

/// Maps a Windows NotificationHandler PrimaryId (+ optional toast XML payload) to a MessengerId.
pub fn classify_wpn_handler(primary_id: &str, payload_hint: Option<&str>) -> Option<MessengerId> {
    let pid = primary_id.to_lowercase();

    // Direct desktop / Store / Phone Link mappings
    if pid.contains("whatsapp") {
        return Some(MessengerId::Whatsapp);
    }
    if pid.contains("viber") {
        return Some(MessengerId::Viber);
    }
    if pid.contains("telegram") || pid.contains("challegram") {
        return Some(MessengerId::Telegram);
    }
    if pid.contains("msteams") || pid.contains("microsoft.teams") || pid.contains("squirrel.teams") {
        return Some(MessengerId::Teams);
    }
    if pid.contains("com.google.android.gm")
        || pid.contains("gmail")
        || pid.contains("windowslive.mail")
        || pid.contains("outlookforwindows")
    {
        return Some(MessengerId::Gmail);
    }

    // Browser notifications: inspect ONLY origin/launch/attribution metadata (never body text)
    if is_browser_handler(primary_id) {
        if let Some(hint) = payload_hint {
            let trimmed = hint.trim();
            if trimmed.contains('<') {
                for origin in extract_browser_origin_hints(trimmed) {
                    if let Some(m) = classify_browser_origin(&origin) {
                        return Some(m);
                    }
                }
            } else {
                return classify_browser_origin(trimmed);
            }
        }
    }

    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedToast {
    pub sender: String,
    pub preview: Option<String>,
    pub attribution: Option<String>,
    pub launch: Option<String>,
}

/// Parses Windows Toast XML payload into sender title, message preview, attribution, and launch arg.
pub fn parse_toast_xml(xml: &str) -> Option<ParsedToast> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut texts: Vec<String> = Vec::new();
    let mut attribution: Option<String> = None;
    let mut launch: Option<String> = None;
    let mut in_text = false;
    let mut current_is_attribution = false;
    let mut current_buf = String::new();

    loop {
        match reader.read_event() {
            Ok(XmlEvent::Start(e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"toast") {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref().eq_ignore_ascii_case(b"launch") {
                            if let Ok(v) = attr.unescape_value() {
                                let clean = v.trim().to_string();
                                if !clean.is_empty() {
                                    launch = Some(clean);
                                }
                            }
                        }
                    }
                } else if e.name().as_ref().eq_ignore_ascii_case(b"text") {
                    in_text = true;
                    current_buf.clear();
                    current_is_attribution = e.attributes().flatten().any(|attr| {
                        attr.key.as_ref().eq_ignore_ascii_case(b"placement")
                            && attr
                                .unescape_value()
                                .map(|v| v.eq_ignore_ascii_case("attribution"))
                                .unwrap_or(false)
                    });
                }
            }
            Ok(XmlEvent::Text(e)) => {
                if in_text {
                    if let Ok(t) = e.unescape() {
                        current_buf.push_str(&t);
                    }
                }
            }
            Ok(XmlEvent::CData(e)) => {
                if in_text {
                    if let Ok(t) = std::str::from_utf8(e.as_ref()) {
                        current_buf.push_str(t);
                    }
                }
            }
            Ok(XmlEvent::End(e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"text") && in_text {
                    let clean = current_buf.trim().to_string();
                    if !clean.is_empty() {
                        if current_is_attribution {
                            attribution = Some(clean);
                        } else {
                            texts.push(clean);
                        }
                    }
                    in_text = false;
                    current_is_attribution = false;
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    if texts.is_empty() {
        return None;
    }

    let sender = texts[0].clone();
    let preview = if texts.len() > 1 {
        let joined = texts[1..].join(" — ");
        if joined.is_empty() {
            None
        } else {
            Some(joined)
        }
    } else {
        None
    };

    Some(ParsedToast {
        sender,
        preview,
        attribution,
        launch,
    })
}

fn normalize_toast_sender(
    messenger: MessengerId,
    sender: String,
    preview: Option<String>,
) -> (String, Option<String>) {
    let low = sender.trim().to_lowercase();
    let is_app_header = matches!(
        (messenger, low.as_str()),
        (MessengerId::Viber, "viber" | "rakuten viber")
            | (MessengerId::Telegram, "telegram" | "telegram desktop")
            | (MessengerId::Whatsapp, "whatsapp")
            | (MessengerId::Teams, "teams" | "microsoft teams")
            | (MessengerId::Gmail, "gmail")
    );
    if is_app_header {
        if let Some(ref p) = preview {
            if let Some((first, rest)) = p.split_once(" — ") {
                let f = first.trim();
                let r = rest.trim();
                if !f.is_empty() {
                    return (
                        f.to_string(),
                        if r.is_empty() { None } else { Some(r.to_string()) },
                    );
                }
            }
        }
    }
    (sender, preview)
}

/// Parses Windows Badge XML (`<badge value="3"/>`) and returns numeric unread count if > 0.
pub fn parse_badge_xml(xml: &str) -> Option<u32> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(XmlEvent::Empty(e)) | Ok(XmlEvent::Start(e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"badge") {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref().eq_ignore_ascii_case(b"value") {
                            if let Ok(val) = attr.unescape_value() {
                                if let Ok(n) = val.trim().parse::<u32>() {
                                    return if n > 0 { Some(n) } else { None };
                                }
                            }
                        }
                    }
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    None
}

/// Extracts unread count from window titles like `Telegram (3)`, `[2] Viber`, `(99+) WhatsApp`,
/// `(2) Chat | Microsoft Teams`, `Входящие (5) - ... - Gmail`, while ignoring years like `(2026)`.
pub fn parse_unread_from_title(title: &str) -> Option<(MessengerId, u32)> {
    static RE_LEADING: OnceLock<Regex> = OnceLock::new();
    static RE_LABELLED: OnceLock<Regex> = OnceLock::new();

    let re_leading = RE_LEADING.get_or_init(|| {
        Regex::new(r"^\s*[\(\[](\d{1,7})\+?[\)\]]\s+").unwrap()
    });
    let re_labelled = RE_LABELLED.get_or_init(|| {
        Regex::new(r"(?i)(?:telegram|viber|whatsapp|teams|inbox|входящие|вхідні|boîte de réception|unread|непрочитанные|непрочитані|non lus)\s*[\(\[](\d{1,7})\+?[\)\]]").unwrap()
    });

    let low = title.to_lowercase();
    let messenger = if low.contains("whatsapp") {
        MessengerId::Whatsapp
    } else if low.contains("viber") {
        MessengerId::Viber
    } else if low.contains("telegram") {
        MessengerId::Telegram
    } else if low.contains("microsoft teams") || low.contains("| teams") {
        MessengerId::Teams
    } else if low.contains("gmail") || low.contains("mail.google.com") {
        MessengerId::Gmail
    } else {
        return None;
    };

    let cap = re_leading.captures(title).or_else(|| re_labelled.captures(title))?;
    let n = cap.get(1)?.as_str().parse::<u32>().ok()?;
    if n > 0 {
        Some((messenger, n))
    } else {
        None
    }
}

fn wpn_dir() -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local_app_data)
            .join("Microsoft")
            .join("Windows")
            .join("Notifications"),
    )
}

fn temp_wpn_dir() -> PathBuf {
    std::env::temp_dir().join(format!("o-o-wpn-{}", std::process::id()))
}

pub fn cleanup_windows_temp() {
    let dir = temp_wpn_dir();
    if dir.exists() {
        let _ = fs::remove_dir_all(&dir);
    }
}

/// Reads registered handlers, disabled-toast diagnostics, and active non-expired toast/badge rows
/// from a Windows WPN SQLite connection.
pub(crate) fn read_wpn_from_connection(
    conn: &Connection,
    enabled_auto: &HashSet<MessengerId>,
    lang: crate::models::Language,
    now_filetime: i64,
    out: &mut OsScanOutput,
) {
    out.wpn_available = true;

    // 1. Detect registered messenger notification channels & disabled s:toast=0 settings
    let mut enabled_handlers: HashSet<MessengerId> = HashSet::new();
    let mut disabled_handlers: HashSet<MessengerId> = HashSet::new();

    let handler_query = r#"
        SELECT h.PrimaryId, COALESCE(s.Value, 1)
        FROM NotificationHandler h
        LEFT JOIN HandlerSettings s
            ON s.HandlerId = h.RecordId AND s.SettingKey = 's:toast'
    "#;

    let mut processed_handlers = false;
    if let Ok(mut stmt) = conn.prepare(handler_query) {
        if let Ok(rows) = stmt.query_map([], |row| {
            let pid: String = row.get(0)?;
            let toast_enabled: i64 = row.get(1).unwrap_or(1);
            Ok((pid, toast_enabled))
        }) {
            processed_handlers = true;
            for (pid, toast_enabled) in rows.flatten() {
                if let Some(m) = classify_wpn_handler(&pid, None) {
                    out.detected_channels.insert(m);
                    remember_store_aumid(m, &pid);
                    if pid.to_lowercase().contains("yourphone") {
                        out.phonelink_channels.insert(m);
                    }
                    if toast_enabled == 0 {
                        disabled_handlers.insert(m);
                    } else {
                        enabled_handlers.insert(m);
                    }
                } else if is_browser_handler(&pid) {
                    // Browser channel can carry Gmail / Web messenger notifications
                    out.detected_channels.insert(MessengerId::Gmail);
                }
            }
        }
    }

    if !processed_handlers {
        if let Ok(mut stmt) = conn.prepare("SELECT PrimaryId FROM NotificationHandler") {
            if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
                for pid in rows.flatten() {
                    if let Some(m) = classify_wpn_handler(&pid, None) {
                        out.detected_channels.insert(m);
                        if pid.to_lowercase().contains("yourphone") {
                            out.phonelink_channels.insert(m);
                        }
                    } else if is_browser_handler(&pid) {
                        out.detected_channels.insert(MessengerId::Gmail);
                    }
                }
            }
        }
    }

    // Warn only if every registered handler for a messenger has OS notifications turned off
    for m in disabled_handlers {
        if !enabled_handlers.contains(&m) {
            out.notes.insert(
                m,
                lang.text(
                    "Windows notifications are disabled for this app in OS Settings",
                    "Сповіщення цієї програми вимкнено у Windows",
                    "Notifications de cette application désactivées dans Windows",
                    "Уведомления Windows отключены для этого приложения в параметрах ОС",
                )
                .to_string(),
            );
        }
    }

    // 2. Read live active (non-expired) toast and badge notifications
    let mut messengers_with_toasts: HashSet<MessengerId> = HashSet::new();
    let mut pending_badges: HashMap<MessengerId, (String, u32, i64)> = HashMap::new();

    let query = r#"
        SELECT n.Id, h.PrimaryId, n.Type, n.Payload, n.ArrivalTime, COALESCE(n.ExpiryTime, 0)
        FROM Notification n
        JOIN NotificationHandler h ON n.HandlerId = h.RecordId
        WHERE n.Type IN ('toast', 'badge')
        ORDER BY n.ArrivalTime DESC
    "#;

    if let Ok(mut stmt) = conn.prepare(query) {
        if let Ok(rows) = stmt.query_map([], |row| {
            let id: i64 = row.get(0)?;
            let primary_id: String = row.get(1)?;
            let ntype: String = row.get(2)?;
            let payload_bytes: Option<Vec<u8>> = row.get(3).ok();
            let arrival: i64 = row.get(4).unwrap_or(0);
            let expiry: i64 = row.get(5).unwrap_or(0);
            Ok((id, primary_id, ntype, payload_bytes, arrival, expiry))
        }) {
            for (notif_id, primary_id, ntype, payload_bytes, arrival, expiry) in rows.flatten() {
                if expiry > 0 && expiry < now_filetime {
                    continue;
                }

                let payload_str = payload_bytes
                    .map(|b| String::from_utf8_lossy(&b).to_string())
                    .unwrap_or_default();

                let Some(messenger) = classify_wpn_handler(&primary_id, Some(&payload_str)) else {
                    continue;
                };
                if !enabled_auto.contains(&messenger) {
                    continue;
                }

                let ts = filetime_to_unix_ms(arrival);

                if ntype.eq_ignore_ascii_case("toast") {
                    if let Some(parsed) = parse_toast_xml(&payload_str) {
                        // Normalize Phone Link / wrapper toasts where first line repeats the app name
                        let (sender, preview) = normalize_toast_sender(messenger, parsed.sender, parsed.preview);
                        messengers_with_toasts.insert(messenger);
                        out.toast_events.push(RawNotificationEvent {
                            external_id: format!("wpn-{notif_id}"),
                            messenger,
                            source_kind: SourceKind::OsToast,
                            sender,
                            sender_id: None,
                            preview,
                            count: 1,
                            timestamp: ts,
                        });
                    }
                } else if ntype.eq_ignore_ascii_case("badge") {
                    if let Some(count) = parse_badge_xml(&payload_str) {
                        let entry = pending_badges
                            .entry(messenger)
                            .or_insert((format!("badge-{notif_id}"), 0, ts));
                        if count > entry.1 {
                            *entry = (format!("badge-{notif_id}"), count, ts);
                        }
                    }
                }
            }
        }
    }

    // Only emit OS badges for messengers that don't already have detailed toast items
    for (messenger, (ext_id, count, ts)) in pending_badges {
        if !messengers_with_toasts.contains(&messenger) {
            out.badge_events.push(RawNotificationEvent {
                external_id: ext_id,
                messenger,
                source_kind: SourceKind::OsBadge,
                sender: format!("{} ({count})", messenger.display_name()),
                sender_id: None,
                preview: Some(local_format!(lang, "Unread messages: {count}",
                "Непрочитаних повідомлень: {count}", "Messages non lus : {count}", "Непрочитанных сообщений: {count}")),
                count,
                timestamp: ts,
            });
        }
    }
}

fn read_wpn_database(
    enabled_auto: &HashSet<MessengerId>,
    lang: crate::models::Language,
    out: &mut OsScanOutput,
) {
    let Some(src_dir) = wpn_dir() else {
        return;
    };
    let src_db = src_dir.join("wpndatabase.db");
    if !src_db.exists() {
        return;
    }

    // Snapshot wpndatabase.db + WAL (without copying live -shm) into an isolated temp directory
    // so SQLite cleanly recovers WAL frames on our private copy without touching WPN locks.
    let snap_dir = temp_wpn_dir();
    let _ = fs::create_dir_all(&snap_dir);

    for stale in ["wpndatabase.db-shm"] {
        let p = snap_dir.join(stale);
        if p.exists() {
            let _ = fs::remove_file(&p);
        }
    }

    for name in ["wpndatabase.db", "wpndatabase.db-wal"] {
        let src = src_dir.join(name);
        let dst = snap_dir.join(name);
        if src.exists() {
            let _ = fs::copy(&src, &dst);
        } else if dst.exists() {
            let _ = fs::remove_file(&dst);
        }
    }

    let snap_db = snap_dir.join("wpndatabase.db");
    let conn = match Connection::open_with_flags(&snap_db, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .or_else(|_| Connection::open_with_flags(&snap_db, OpenFlags::SQLITE_OPEN_READ_ONLY))
    {
        Ok(c) => c,
        Err(_) => return,
    };

    let now_ft = unix_ms_to_filetime(Utc::now().timestamp_millis());
    read_wpn_from_connection(&conn, enabled_auto, lang, now_ft, out);
    drop(conn);
}

fn scan_processes_and_windows(
    enabled_auto: &HashSet<MessengerId>,
    out: &mut OsScanOutput,
) {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut native_messenger_pids: HashSet<u32> = HashSet::new();

    for (pid, process) in sys.processes() {
        let name = process.name().to_string_lossy().to_lowercase();
        if name.contains("whatsapp") {
            out.running_apps.insert(MessengerId::Whatsapp);
            native_messenger_pids.insert(pid.as_u32());
        } else if name.contains("viber") {
            out.running_apps.insert(MessengerId::Viber);
            native_messenger_pids.insert(pid.as_u32());
        } else if name.contains("telegram") {
            out.running_apps.insert(MessengerId::Telegram);
            native_messenger_pids.insert(pid.as_u32());
        } else if name.contains("ms-teams") || name == "teams.exe" {
            out.running_apps.insert(MessengerId::Teams);
            native_messenger_pids.insert(pid.as_u32());
        } else if name.contains("phoneexperiencehost") {
            out.phonelink_running = true;
        } else if name.contains("outlook")
            || name.contains("thunderbird")
            || name == "chrome.exe"
            || name == "msedge.exe"
            || name == "firefox.exe"
            || name == "brave.exe"
            || name == "opera.exe"
            || name == "vivaldi.exe"
        {
            out.running_apps.insert(MessengerId::Gmail);
        }
    }

    // Enumerate visible top-level windows + hidden-to-tray native messenger windows
    let titles = enumerate_messenger_window_titles(&native_messenger_pids);
    let already_reported: HashSet<MessengerId> = out
        .toast_events
        .iter()
        .chain(out.badge_events.iter())
        .map(|e| e.messenger)
        .collect();

    let mut best_counts: HashMap<MessengerId, (u32, String)> = HashMap::new();
    for title in titles {
        if let Some((messenger, count)) = parse_unread_from_title(&title) {
            if !enabled_auto.contains(&messenger) || already_reported.contains(&messenger) {
                continue;
            }
            let entry = best_counts.entry(messenger).or_insert((0, title.clone()));
            if count > entry.0 {
                *entry = (count, title);
            }
        }
    }

    for (messenger, (count, title)) in best_counts {
        out.window_events.push(RawNotificationEvent {
            external_id: format!("win-{}", messenger.as_str()),
            messenger,
            source_kind: SourceKind::WindowTitle,
            sender: format!("{} ({count})", messenger.display_name()),
            sender_id: None,
            preview: Some(title),
            count,
            timestamp: 0,
        });
    }
}

fn enumerate_messenger_window_titles(native_messenger_pids: &HashSet<u32>) -> Vec<String> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    struct EnumContext<'a> {
        native_pids: &'a HashSet<u32>,
        titles: Vec<String>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut EnumContext<'_>);
        let visible = IsWindowVisible(hwnd) != 0;
        if !visible {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if !ctx.native_pids.contains(&pid) {
                return 1;
            }
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if copied > 0 {
            let title = String::from_utf16_lossy(&buf[..copied as usize]);
            ctx.titles.push(title);
        }
        1
    }

    let mut ctx = EnumContext {
        native_pids: native_messenger_pids,
        titles: Vec::new(),
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut ctx as *mut EnumContext<'_> as LPARAM);
    }
    ctx.titles
}

pub fn scan_windows(enabled_auto_messengers: &HashSet<MessengerId>, lang: crate::models::Language) -> OsScanOutput {
    let mut out = OsScanOutput::default();
    read_wpn_database(enabled_auto_messengers, lang, &mut out);
    scan_processes_and_windows(enabled_auto_messengers, &mut out);
    out
}

/// Atomically positions, resizes, and optionally shows the popup window in a single Win32 call
/// so there is zero top-to-bottom jump on reveal or accordion expand/collapse.
pub fn set_hwnd_bounds(
    hwnd: *mut core::ffi::c_void,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    show: bool,
    activate: bool,
) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOZORDER,
        SWP_SHOWWINDOW,
    };
    unsafe {
        if show {
            let flags = if activate {
                SWP_SHOWWINDOW
            } else {
                SWP_SHOWWINDOW | SWP_NOACTIVATE
            };
            SetWindowPos(hwnd as HWND, HWND_TOPMOST, x, y, w, h, flags);
            if activate {
                let _ = SetForegroundWindow(hwnd as HWND);
            }
        } else {
            SetWindowPos(
                hwnd as HWND,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}

pub fn hide_hwnd(hwnd: *mut core::ffi::c_void) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    unsafe {
        ShowWindow(hwnd as HWND, SW_HIDE);
    }
}

pub fn is_hwnd_visible(hwnd: *mut core::ffi::c_void) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    unsafe { IsWindowVisible(hwnd as HWND) != 0 }
}

fn launch_via_explorer(target: &str) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(target)
        .spawn()
        .map_err(|e| format!("Could not open {target}: {e}"))?;
    Ok(())
}

fn launch_exe_if_exists(path: &PathBuf) -> bool {
    if path.exists() {
        std::process::Command::new(path).spawn().is_ok()
    } else {
        false
    }
}

fn title_matches_messenger(messenger: MessengerId, title_lower: &str) -> bool {
    match messenger {
        MessengerId::Whatsapp => title_lower.contains("whatsapp"),
        MessengerId::Viber => title_lower.contains("viber"),
        MessengerId::Telegram => title_lower.contains("telegram"),
        MessengerId::Teams => {
            title_lower.contains("microsoft teams") || title_lower.contains("| teams")
        }
        MessengerId::Gmail => {
            title_lower.contains("gmail")
                || title_lower.contains("mail.google.com")
                || title_lower.contains("outlook")
                || title_lower.contains("thunderbird")
        }
        MessengerId::Custom => false,
    }
}

unsafe fn force_foreground_window(
    hwnd: windows_sys::Win32::Foundation::HWND,
    target_pid: u32,
) -> bool {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId,
        IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    let fg = GetForegroundWindow();
    let cur_tid = GetCurrentThreadId();
    let fg_tid = if !fg.is_null() {
        GetWindowThreadProcessId(fg, std::ptr::null_mut())
    } else {
        0
    };
    let target_tid = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());

    if fg_tid != 0 && fg_tid != cur_tid {
        AttachThreadInput(cur_tid, fg_tid, 1);
    }
    if target_tid != 0 && target_tid != cur_tid {
        AttachThreadInput(cur_tid, target_tid, 1);
    }

    AllowSetForegroundWindow(target_pid);
    if IsIconic(hwnd) != 0 {
        ShowWindow(hwnd, SW_RESTORE);
    } else {
        ShowWindow(hwnd, SW_SHOW);
    }
    BringWindowToTop(hwnd);
    let ok = SetForegroundWindow(hwnd) != 0 || GetForegroundWindow() == hwnd;

    if target_tid != 0 && target_tid != cur_tid {
        AttachThreadInput(cur_tid, target_tid, 0);
    }
    if fg_tid != 0 && fg_tid != cur_tid {
        AttachThreadInput(cur_tid, fg_tid, 0);
    }
    ok
}

/// Brings a running messenger window to the foreground, or wakes/launches the desktop app,
/// MSIX Store app (`shell:AppsFolder\<AUMID>`), or Gmail URL via Explorer.
pub fn open_messenger_windows(messenger: MessengerId) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE,
        GW_OWNER, WS_EX_TOOLWINDOW,
    };

    if messenger == MessengerId::Custom {
        return Ok(());
    }

    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut target_pids: HashSet<u32> = HashSet::new();
    let mut running_exe_path: Option<PathBuf> = None;

    for (pid, process) in sys.processes() {
        let name = process.name().to_string_lossy().to_lowercase();
        let matched = match messenger {
            MessengerId::Whatsapp => name.contains("whatsapp"),
            MessengerId::Viber => name.contains("viber"),
            MessengerId::Telegram => name.contains("telegram"),
            MessengerId::Teams => name.contains("ms-teams") || name == "teams.exe",
            MessengerId::Gmail => {
                name.contains("outlook")
                    || name.contains("thunderbird")
                    || name == "chrome.exe"
                    || name == "msedge.exe"
                    || name == "firefox.exe"
                    || name == "brave.exe"
                    || name == "opera.exe"
                    || name == "vivaldi.exe"
            }
            MessengerId::Custom => false,
        };
        if matched {
            target_pids.insert(pid.as_u32());
            if running_exe_path.is_none()
                && matches!(messenger, MessengerId::Telegram | MessengerId::Viber)
            {
                if let Some(p) = process.exe() {
                    running_exe_path = Some(p.to_path_buf());
                }
            }
        }
    }

    struct FindCtx<'a> {
        messenger: MessengerId,
        target_pids: &'a HashSet<u32>,
        best: Option<(i32, HWND, u32)>,
    }

    // Only inspect VISIBLE top-level main windows (never hidden Qt/WebView2 helper windows!)
    unsafe extern "system" fn find_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let ctx = &mut *(lparam as *mut FindCtx<'_>);

        let owner = GetWindow(hwnd, GW_OWNER);
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if !owner.is_null() || (ex_style & WS_EX_TOOLWINDOW) != 0 {
            return 1;
        }

        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize]);
        let title_low = title.to_lowercase();
        let title_match = title_matches_messenger(ctx.messenger, &title_low);

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let pid_match = ctx.target_pids.contains(&pid);

        if ctx.messenger == MessengerId::Gmail {
            if !title_match {
                return 1;
            }
        } else if !pid_match && !title_match {
            return 1;
        }

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let _ = GetWindowRect(hwnd, &mut rect);
        let w = (rect.right - rect.left).max(0);
        let h = (rect.bottom - rect.top).max(0);
        let minimized = IsIconic(hwnd) != 0;
        if !minimized && (w < 200 || h < 150) {
            return 1;
        }

        let mut score = 0i32;
        if title_match {
            score += 80;
        }
        if pid_match {
            score += 50;
        }
        if !minimized {
            score += 20;
        }

        let better = ctx
            .best
            .map(|(best_score, _, _)| score > best_score)
            .unwrap_or(true);
        if better {
            ctx.best = Some((score, hwnd, pid));
        }
        1
    }

    let mut ctx = FindCtx {
        messenger,
        target_pids: &target_pids,
        best: None,
    };
    unsafe {
        EnumWindows(Some(find_proc), &mut ctx as *mut FindCtx<'_> as LPARAM);
    }

    if let Some((_, hwnd, pid)) = ctx.best {
        if unsafe { force_foreground_window(hwnd, pid) } {
            return Ok(());
        }
    }

    // Wake tray-minimized / Store / closed app via OS-sanctioned activation (always gets focus!)
    match messenger {
        MessengerId::Telegram => {
            if let Some(exe) = running_exe_path {
                if launch_exe_if_exists(&exe) {
                    return Ok(());
                }
            }
            if let Some(roaming) = dirs::config_dir() {
                let exe = roaming.join("Telegram Desktop").join("Telegram.exe");
                if launch_exe_if_exists(&exe) {
                    return Ok(());
                }
            }
            launch_via_explorer("tg://")
        }
        MessengerId::Viber => {
            if let Some(exe) = running_exe_path {
                if launch_exe_if_exists(&exe) {
                    return Ok(());
                }
            }
            if let Some(local) = dirs::data_local_dir() {
                let exe = local.join("Viber").join("Viber.exe");
                if launch_exe_if_exists(&exe) {
                    return Ok(());
                }
            }
            launch_via_explorer("viber://")
        }
        MessengerId::Whatsapp => {
            let aumid = get_detected_store_aumid(MessengerId::Whatsapp)
                .unwrap_or_else(|| "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App".to_string());
            launch_via_explorer(&format!("shell:AppsFolder\\{aumid}"))
                .or_else(|_| launch_via_explorer("whatsapp://"))
        }
        MessengerId::Teams => {
            let aumid = get_detected_store_aumid(MessengerId::Teams)
                .unwrap_or_else(|| "MSTeams_8wekyb3d8bbwe!MSTeams".to_string());
            launch_via_explorer(&format!("shell:AppsFolder\\{aumid}"))
                .or_else(|_| launch_via_explorer("msteams://"))
        }
        MessengerId::Gmail => launch_via_explorer("https://mail.google.com"),
        MessengerId::Custom => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_toast_xml() {
        let xml = r#"
        <toast launch="origin=https://mail.google.com">
          <visual>
            <binding template="ToastGeneric">
              <text>Анна Петрова</text>
              <text>Привет! Ты видел письмо?</text>
              <text placement="attribution">mail.google.com</text>
            </binding>
          </visual>
        </toast>
        "#;
        let parsed = parse_toast_xml(xml).expect("should parse toast");
        assert_eq!(parsed.sender, "Анна Петрова");
        assert_eq!(parsed.preview.as_deref(), Some("Привет! Ты видел письмо?"));
        assert_eq!(parsed.attribution.as_deref(), Some("mail.google.com"));
        assert_eq!(parsed.launch.as_deref(), Some("origin=https://mail.google.com"));
    }

    #[test]
    fn parses_badge_xml_counts() {
        assert_eq!(parse_badge_xml(r#"<badge value="0"/>"#), None);
        assert_eq!(parse_badge_xml(r#"<badge value="5"/>"#), Some(5));
        assert_eq!(parse_badge_xml(r#"<badge value="activity"/>"#), None);
    }

    #[test]
    fn classifies_desktop_phonelink_and_browser_handlers_without_body_false_positives() {
        assert_eq!(
            classify_wpn_handler("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", None),
            Some(MessengerId::Whatsapp)
        );
        assert_eq!(
            classify_wpn_handler(
                "Microsoft.YourPhone_8wekyb3d8bbwe!YourPhoneNotifications_com.viber.voip",
                None
            ),
            Some(MessengerId::Viber)
        );
        assert_eq!(
            classify_wpn_handler("Telegram.TelegramDesktop", None),
            Some(MessengerId::Telegram)
        );
        assert_eq!(
            classify_wpn_handler(
                "Microsoft.YourPhone_8wekyb3d8bbwe!YourPhoneNotifications_org.thunderdog.challegram",
                None
            ),
            Some(MessengerId::Telegram)
        );
        assert_eq!(
            classify_wpn_handler("MSTeams_8wekyb3d8bbwe!MSTeams", None),
            Some(MessengerId::Teams)
        );
        assert_eq!(
            classify_wpn_handler(
                "Chrome",
                Some(r#"<text placement="attribution">mail.google.com</text>"#)
            ),
            Some(MessengerId::Gmail)
        );
        // Real FirefoxToast XML from Facebook mentioning Telegram/WhatsApp/Gmail in body MUST NOT false-positive!
        let fb_firefox = r#"<toast launch="program&#xA;firefox&#xA;action&#xA;{&quot;origin&quot;:&quot;https://www.facebook.com&quot;}"><visual><binding template="ToastImageAndText04"><text id="1">News Page</text><text id="2">Join our Telegram and WhatsApp or Gmail newsletter!</text><text id="3" placement="attribution">via www.facebook.com</text></binding></visual></toast>"#;
        assert_eq!(
            classify_wpn_handler("FirefoxToast-308046B0AF4A39CB", Some(fb_firefox)),
            None
        );
        // Real FirefoxToast XML from Gmail origin MUST classify as Gmail!
        let gmail_firefox = r#"<toast launch="program&#xA;firefox&#xA;action&#xA;{&quot;origin&quot;:&quot;https://mail.google.com&quot;}"><visual><binding template="ToastImageAndText04"><text id="1">Анна</text><text id="2">Новое письмо</text><text id="3" placement="attribution">via mail.google.com</text></binding></visual></toast>"#;
        assert_eq!(
            classify_wpn_handler("FirefoxToast-308046B0AF4A39CB", Some(gmail_firefox)),
            Some(MessengerId::Gmail)
        );
        // Teams new cloud domain in Edge
        let teams_edge = r#"<toast launch="https://teams.cloud.microsoft/chat"><visual><binding template="ToastGeneric"><text>Босс</text><text>Привет</text></binding></visual></toast>"#;
        assert_eq!(classify_wpn_handler("MSEdge", Some(teams_edge)), Some(MessengerId::Teams));
    }

    #[test]
    fn parses_unread_counts_from_window_titles_and_ignores_years() {
        assert_eq!(
            parse_unread_from_title("(3) Chat | Microsoft Teams"),
            Some((MessengerId::Teams, 3))
        );
        assert_eq!(
            parse_unread_from_title("Входящие (12) - user@gmail.com - Gmail"),
            Some((MessengerId::Gmail, 12))
        );
        for title in ["Вхідні (3) - Gmail", "Boîte de réception (3) - Gmail"] {
            assert_eq!(parse_unread_from_title(title), Some((MessengerId::Gmail, 3)));
        }
        assert_eq!(
            parse_unread_from_title("Telegram (4)"),
            Some((MessengerId::Telegram, 4))
        );
        assert_eq!(
            parse_unread_from_title("Telegram (631248)"),
            Some((MessengerId::Telegram, 631248))
        );
        assert_eq!(
            parse_unread_from_title("[2] Viber"),
            Some((MessengerId::Viber, 2))
        );
        assert_eq!(
            parse_unread_from_title("(99+) WhatsApp"),
            Some((MessengerId::Whatsapp, 99))
        );
        assert_eq!(parse_unread_from_title("Telegram"), None);
        // Must NOT mistake a 4-digit year in a subject/chat name for unread count!
        assert_eq!(
            parse_unread_from_title("Отчёт (2026) - user@gmail.com - Gmail"),
            None
        );
        assert_eq!(
            parse_unread_from_title("План (2026) | Microsoft Teams"),
            None
        );
    }

    #[test]
    fn reads_wpn_sqlite_filtering_expired_and_detecting_disabled_handlers() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE NotificationHandler (RecordId INTEGER PRIMARY KEY, PrimaryId TEXT NOT NULL);
            CREATE TABLE HandlerSettings (HandlerId INTEGER, SettingKey TEXT, Value INTEGER);
            CREATE TABLE Notification (
                Id INTEGER PRIMARY KEY,
                HandlerId INTEGER,
                Type TEXT,
                Payload BLOB,
                ArrivalTime INTEGER,
                ExpiryTime INTEGER
            );
            "#,
        )
        .unwrap();

        let now_ms = 1_796_570_000_000i64;
        let now_ft = unix_ms_to_filetime(now_ms);
        let past_ft = unix_ms_to_filetime(now_ms - 60_000);
        let future_ft = unix_ms_to_filetime(now_ms + 3_600_000);

        conn.execute(
            "INSERT INTO NotificationHandler (RecordId, PrimaryId) VALUES (1, '5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO NotificationHandler (RecordId, PrimaryId) VALUES (2, 'Telegram.TelegramDesktop')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO NotificationHandler (RecordId, PrimaryId) VALUES (3, 'Microsoft.YourPhone_8wekyb3d8bbwe!YourPhoneNotifications_com.viber.voip')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO NotificationHandler (RecordId, PrimaryId) VALUES (4, 'FirefoxToast-308046B0AF4A39CB')",
            [],
        ).unwrap();

        // Mark Telegram OS notifications as disabled
        conn.execute(
            "INSERT INTO HandlerSettings (HandlerId, SettingKey, Value) VALUES (2, 's:toast', 0)",
            [],
        ).unwrap();

        // Active WhatsApp toast
        conn.execute(
            "INSERT INTO Notification VALUES (10, 1, 'toast', ?1, ?2, ?3)",
            rusqlite::params![
                "<toast><visual><binding><text>Олег</text><text>Привет</text></binding></visual></toast>".as_bytes(),
                now_ft,
                future_ft,
            ],
        ).unwrap();

        // Expired Viber Phone Link toast (should be ignored!)
        conn.execute(
            "INSERT INTO Notification VALUES (11, 3, 'toast', ?1, ?2, ?3)",
            rusqlite::params![
                "<toast><visual><binding><text>Старое</text><text>Истекло</text></binding></visual></toast>".as_bytes(),
                past_ft,
                past_ft,
            ],
        ).unwrap();

        // Facebook Firefox toast mentioning "WhatsApp" in text (should be ignored!)
        conn.execute(
            "INSERT INTO Notification VALUES (12, 4, 'toast', ?1, ?2, 0)",
            rusqlite::params![
                b"<toast launch=\"{&quot;origin&quot;:&quot;https://www.facebook.com&quot;}\"><visual><binding><text>FB</text><text>Write us on WhatsApp!</text><text placement=\"attribution\">via www.facebook.com</text></binding></visual></toast>".as_slice(),
                now_ft,
            ],
        ).unwrap();

        let enabled: HashSet<MessengerId> = MessengerId::PRIMARY.into_iter().collect();
        let mut out = OsScanOutput::default();
        read_wpn_from_connection(&conn, &enabled, crate::models::Language::Ru, now_ft, &mut out);

        assert!(out.wpn_available);
        assert!(out.detected_channels.contains(&MessengerId::Whatsapp));
        assert!(out.detected_channels.contains(&MessengerId::Telegram));
        assert!(out.detected_channels.contains(&MessengerId::Viber));
        assert!(out.phonelink_channels.contains(&MessengerId::Viber));
        assert!(out.notes.contains_key(&MessengerId::Telegram));
        assert!(!out.notes.contains_key(&MessengerId::Whatsapp));

        // Only the active non-expired WhatsApp toast should be emitted
        assert_eq!(out.toast_events.len(), 1);
        assert_eq!(out.toast_events[0].messenger, MessengerId::Whatsapp);
        assert_eq!(out.toast_events[0].sender, "Олег");
    }
}
