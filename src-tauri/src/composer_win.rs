//! Windows-native AI Composer backend:
//! - Global hotkey listener (`RegisterHotKey` on a dedicated Win32 message thread)
//! - Active window UI Automation context & draft extractor
//! - Win32 GDI screen capture + smart chat-region crop + PNG base64 encoding
//! - Native offline Windows WinRT OCR (`Windows.Media.Ocr.OcrEngine`)
//! - Safe clipboard-preserving `Ctrl+V` paste back into the original input field

use crate::models::OcrMode;

#[derive(Debug, Clone)]
pub struct CapturedContext {
    pub target_hwnd: isize,
    pub monitor_rect: (i32, i32, i32, i32), // (x, y, width, height)
    pub app_title: String,
    pub capture_method: String, // "uia" | "windows_ocr" | "vision_llm" | "none"
    pub raw_context: String,
    pub draft_text: String,
    pub has_initial_draft: bool,
    pub screenshot_png_b64: Option<String>,
    pub ocr_warning: Option<String>,
}

/// Repairs common Windows WinRT OCR glitches in URL schemes & well-known domains
/// (e.g. `bgps://`, `htps://`, `qithub.com`).
pub fn repair_ocr_urls(text: &str) -> String {
    use regex::Regex;
    use std::sync::OnceLock;

    static RE_SCHEME: OnceLock<Regex> = OnceLock::new();
    static RE_GITHUB: OnceLock<Regex> = OnceLock::new();

    let re_scheme = RE_SCHEME.get_or_init(|| {
        Regex::new(r"(?i)\b(?:bgps|btps|htps|htpps|hllps|hlps|hUps|h[tf1l]{2}ps)://").unwrap()
    });
    let re_github = RE_GITHUB.get_or_init(|| Regex::new(r"(?i)\bqithub\.com\b").unwrap());

    let step1 = re_scheme.replace_all(text, "https://");
    re_github.replace_all(&step1, "github.com").into_owned()
}

/// Validates and opens an http(s) URL in the user's default browser safely.
pub fn open_external_url(raw_url: &str) -> Result<(), String> {
    let repaired = repair_ocr_urls(raw_url.trim());
    let cleaned = repaired.trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ')' | ']' | '>' | '"' | '\''));
    if cleaned.is_empty() || cleaned.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(crate::models::ui_language().text(
                "Invalid link",
                "Некоректне посилання",
                "Lien non valide",
                "Некорректная ссылка",
            ).to_string());
    }
    let normalized = if cleaned.to_lowercase().starts_with("https://")
        || cleaned.to_lowercase().starts_with("http://")
    {
        cleaned.to_string()
    } else if cleaned.contains("://") || cleaned.contains(':') {
        return Err(crate::models::ui_language().text(
                "Only HTTP and HTTPS links are supported",
                "Підтримуються лише HTTP та HTTPS",
                "Seuls les liens HTTP et HTTPS sont acceptés",
                "Поддерживаются только http/https ссылки",
            ).to_string());
    } else {
        format!("https://{cleaned}")
    };

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg(&normalized)
            .spawn()
            .map_err(|e| local_format!(crate::models::ui_language(),
                "Could not open link: {e}",
                "Не вдалося відкрити посилання: {e}",
                "Impossible d’ouvrir le lien: {e}",
                "Не удалось открыть ссылку: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&normalized)
            .spawn()
            .map_err(|e| format!("Failed to open link: {e}"))?;
        Ok(())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&normalized)
            .spawn()
            .map_err(|e| format!("Failed to open link: {e}"))?;
        Ok(())
    }
}

/// Parses a human-readable hotkey like `"Ctrl+Alt+Shift+Enter"` into `(win32_mods, vk_code)`.
pub fn parse_hotkey_string(hotkey: &str) -> Result<(u32, u32), String> {
    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_WIN: u32 = 0x0008;
    const MOD_NOREPEAT: u32 = 0x4000;

    let mut mods: u32 = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;

    for part in hotkey.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        match part.to_lowercase().as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" | "option" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" | "meta" | "cmd" => mods |= MOD_WIN,
            "enter" | "return" => vk = Some(0x0D),
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "esc" | "escape" => vk = Some(0x1B),
            "up" | "arrowup" => vk = Some(0x26),
            "down" | "arrowdown" => vk = Some(0x28),
            "left" | "arrowleft" => vk = Some(0x25),
            "right" | "arrowright" => vk = Some(0x27),
            "insert" => vk = Some(0x2D),
            "delete" | "del" => vk = Some(0x2E),
            "f1" => vk = Some(0x70),
            "f2" => vk = Some(0x71),
            "f3" => vk = Some(0x72),
            "f4" => vk = Some(0x73),
            "f5" => vk = Some(0x74),
            "f6" => vk = Some(0x75),
            "f7" => vk = Some(0x76),
            "f8" => vk = Some(0x77),
            "f9" => vk = Some(0x78),
            "f10" => vk = Some(0x79),
            "f11" => vk = Some(0x7A),
            "f12" => vk = Some(0x7B),
            other if other.len() == 1 => {
                let ch = other.chars().next().unwrap().to_ascii_uppercase();
                if ch.is_ascii_alphanumeric() {
                    vk = Some(ch as u32);
                } else {
                    return Err(local_format!(crate::models::ui_language(),
                "Unknown key: {part}",
                "Невідома клавіша: {part}",
                "Touche inconnue: {part}",
                "Неизвестная клавиша: {part}"));
                }
            }
            _ => return Err(local_format!(crate::models::ui_language(),
                "Unknown shortcut key: {part}",
                "Невідома клавіша у сполученні: {part}",
                "Touche de raccourci inconnue: {part}",
                "Неизвестная клавиша в хоткее: {part}")),
        }
    }

    let key = vk.ok_or_else(|| crate::models::ui_language().text(
                "Choose a shortcut key",
                "Виберіть клавішу",
                "Choisissez une touche",
                "В хоткее не указана основная клавиша",
            ).to_string())?;
    if mods == MOD_NOREPEAT {
        return Err(crate::models::ui_language().text(
                "Add Ctrl, Alt or Shift",
                "Додайте Ctrl, Alt або Shift",
                "Ajoutez Ctrl, Alt ou Maj",
                "Добавьте хотя бы один модификатор (Ctrl, Alt, Shift)",
            ).to_string());
    }
    Ok((mods, key))
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    use std::ffi::c_void;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{GlobalFree, HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        GetDC, GetDIBits, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, SRCCOPY,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData,
        GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, RegisterHotKey, SendInput, UnregisterHotKey, INPUT, INPUT_0,
        INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL, VK_LCONTROL, VK_LMENU,
        VK_LSHIFT, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetSystemMetrics,
        GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsIconic, PostThreadMessageW, SetForegroundWindow, SetWindowPos, ShowWindow,
        GUITHREADINFO, HWND_TOPMOST, MSG, SM_CXSCREEN, SM_CYSCREEN, SWP_SHOWWINDOW, SW_RESTORE,
        WM_APP, WM_HOTKEY,
    };

    const HOTKEY_ID: i32 = 0x004F;
    const WM_UPDATE_HOTKEY: u32 = WM_APP + 17;
    const CF_UNICODETEXT: u32 = 13;

    struct HotkeyConfigState {
        enabled: bool,
        hotkey: String,
        last_error: Option<String>,
    }

    pub struct HotkeyController {
        thread_id: u32,
        state: Arc<Mutex<HotkeyConfigState>>,
    }

    impl HotkeyController {
        pub fn start<F>(enabled: bool, hotkey: String, on_trigger: F) -> Self
        where
            F: Fn() + Send + Sync + 'static,
        {
            let state = Arc::new(Mutex::new(HotkeyConfigState {
                enabled,
                hotkey,
                last_error: None,
            }));
            let state_bg = Arc::clone(&state);
            let (tx, rx) = std::sync::mpsc::channel::<u32>();

            std::thread::spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                let _ = tx.send(tid);

                let apply_registration = |st: &Arc<Mutex<HotkeyConfigState>>| {
                    unsafe {
                        let _ = UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
                    }
                    let mut guard = st.lock().unwrap();
                    guard.last_error = None;
                    if !guard.enabled {
                        return;
                    }
                    match parse_hotkey_string(&guard.hotkey) {
                        Ok((mods, vk)) => {
                            let ok = unsafe {
                                RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, mods, vk) != 0
                            };
                            if !ok {
                                guard.last_error = Some(local_format!(crate::models::ui_language(),
                "Cannot register shortcut {}",
                "Не вдалося зареєструвати сполучення {}",
                "Impossible d’enregistrer le raccourci {}",
                "Не удалось зарегистрировать хоткей {} (возможно, занят другим приложением)",
                                    guard.hotkey
                                ));
                            }
                        }
                        Err(e) => {
                            guard.last_error = Some(e);
                        }
                    }
                };

                apply_registration(&state_bg);

                let mut msg: MSG = unsafe { std::mem::zeroed() };
                loop {
                    let res = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
                    if res <= 0 {
                        break;
                    }
                    if msg.message == WM_HOTKEY && msg.wParam as i32 == HOTKEY_ID {
                        on_trigger();
                    } else if msg.message == WM_UPDATE_HOTKEY {
                        apply_registration(&state_bg);
                    }
                }

                unsafe {
                    let _ = UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
                }
            });

            let thread_id = rx.recv_timeout(Duration::from_secs(2)).unwrap_or(0);
            Self { thread_id, state }
        }

        pub fn update(&self, enabled: bool, hotkey: &str) {
            {
                let mut guard = self.state.lock().unwrap();
                guard.enabled = enabled;
                guard.hotkey = hotkey.to_string();
            }
            if self.thread_id != 0 {
                unsafe {
                    let _ = PostThreadMessageW(self.thread_id, WM_UPDATE_HOTKEY, 0, 0);
                }
            }
        }
    }

    pub fn show_fullscreen_overlay(
        hwnd: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) {
        unsafe {
            SetWindowPos(
                hwnd as HWND,
                HWND_TOPMOST,
                x,
                y,
                w.max(640),
                h.max(480),
                SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(hwnd as HWND);
        }
    }

    fn get_window_title(hwnd: HWND) -> String {
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if copied > 0 {
                String::from_utf16_lossy(&buf[..copied as usize])
            } else {
                String::new()
            }
        }
    }

    fn get_monitor_rect_for_hwnd(hwnd: HWND) -> (i32, i32, i32, i32) {
        unsafe {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if !hmon.is_null() && GetMonitorInfoW(hmon, &mut info) != 0 {
                let r = info.rcMonitor;
                return (r.left, r.top, (r.right - r.left).max(640), (r.bottom - r.top).max(480));
            }
            let w = GetSystemMetrics(SM_CXSCREEN).max(1024);
            let h = GetSystemMetrics(SM_CYSCREEN).max(720);
            (0, 0, w, h)
        }
    }

    /// Captures a screen rectangle `(x, y, w, h)` into a top-down 32-bit BGRA pixel buffer.
    fn capture_screen_bgra(x: i32, y: i32, w: i32, h: i32) -> Option<(u32, u32, Vec<u8>)> {
        if w < 16 || h < 16 {
            return None;
        }
        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return None;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return None;
            }
            let bmp = CreateCompatibleBitmap(screen_dc, w, h);
            if bmp.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return None;
            }

            let old = SelectObject(mem_dc, bmp);
            let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY) != 0;

            let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
            let got = if ok {
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = w;
                bmi.bmiHeader.biHeight = -h; // top-down DIB
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;
                GetDIBits(
                    mem_dc,
                    bmp,
                    0,
                    h as u32,
                    pixels.as_mut_ptr() as *mut c_void,
                    &mut bmi,
                    DIB_RGB_COLORS,
                ) > 0
            } else {
                false
            };

            SelectObject(mem_dc, old);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);

            if !got {
                return None;
            }
            // Ensure alpha channel is 255 for clean PNG & WinRT SoftwareBitmap
            for chunk in pixels.chunks_exact_mut(4) {
                chunk[3] = 255;
            }
            Some((w as u32, h as u32, pixels))
        }
    }

    fn crop_bgra(
        src_w: u32,
        src_h: u32,
        src: &[u8],
        rx: u32,
        ry: u32,
        rw: u32,
        rh: u32,
    ) -> (u32, u32, Vec<u8>) {
        let rx = rx.min(src_w.saturating_sub(1));
        let ry = ry.min(src_h.saturating_sub(1));
        let rw = rw.min(src_w.saturating_sub(rx)).max(1);
        let rh = rh.min(src_h.saturating_sub(ry)).max(1);
        let mut out = vec![0u8; (rw as usize) * (rh as usize) * 4];
        for row in 0..rh {
            let s_off = (((ry + row) as usize) * (src_w as usize) + (rx as usize)) * 4;
            let d_off = ((row as usize) * (rw as usize)) * 4;
            let len = (rw as usize) * 4;
            out[d_off..d_off + len].copy_from_slice(&src[s_off..s_off + len]);
        }
        (rw, rh, out)
    }

    fn encode_bgra_to_png_base64(w: u32, h: u32, bgra: &[u8]) -> Option<String> {
        if w == 0 || h == 0 {
            return None;
        }
        // Downscale wide images to <= 1280px wide for fast Vision API transfer
        let (out_w, out_h, rgba) = if w > 1280 {
            let scale = 1280.0 / (w as f64);
            let nw = 1280u32;
            let nh = ((h as f64) * scale).round().max(1.0) as u32;
            let mut buf = vec![0u8; (nw as usize) * (nh as usize) * 4];
            for dy in 0..nh {
                let sy = ((dy as f64) / scale).floor().min((h - 1) as f64) as usize;
                for dx in 0..nw {
                    let sx = ((dx as f64) / scale).floor().min((w - 1) as f64) as usize;
                    let si = (sy * (w as usize) + sx) * 4;
                    let di = ((dy as usize) * (nw as usize) + (dx as usize)) * 4;
                    buf[di] = bgra[si + 2];
                    buf[di + 1] = bgra[si + 1];
                    buf[di + 2] = bgra[si];
                    buf[di + 3] = 255;
                }
            }
            (nw, nh, buf)
        } else {
            let mut buf = vec![0u8; bgra.len()];
            for (src_px, dst_px) in bgra.chunks_exact(4).zip(buf.chunks_exact_mut(4)) {
                dst_px[0] = src_px[2];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[0];
                dst_px[3] = 255;
            }
            (w, h, buf)
        };

        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, out_w, out_h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().ok()?;
            writer.write_image_data(&rgba).ok()?;
        }
        Some(B64.encode(&png_bytes))
    }

    // ==================== WINRT OCR ====================

    pub fn list_windows_ocr_languages() -> Vec<String> {
        use windows::Media::Ocr::OcrEngine;
        let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Ok(size) = langs.Size() {
            for i in 0..size {
                if let Ok(lang) = langs.GetAt(i) {
                    if let Ok(tag) = lang.LanguageTag() {
                        out.push(tag.to_string());
                    }
                }
            }
        }
        out
    }

    fn run_winrt_ocr_with_lang(
        bitmap: &windows::Graphics::Imaging::SoftwareBitmap,
        lang_tag: Option<&str>,
    ) -> Result<String, String> {
        use windows::core::HSTRING;
        use windows::Globalization::Language;
        use windows::Media::Ocr::OcrEngine;

        let engine = if let Some(tag) = lang_tag {
            let lang = Language::CreateLanguage(&HSTRING::from(tag))
                .map_err(|e| format!("Language init error ({tag}): {e}"))?;
            OcrEngine::TryCreateFromLanguage(&lang)
                .map_err(|e| format!("OCR engine unavailable for {tag}: {e}"))?
        } else {
            OcrEngine::TryCreateFromUserProfileLanguages()
                .map_err(|e| format!("OCR engine unavailable: {e}"))?
        };

        let async_op = engine
            .RecognizeAsync(bitmap)
            .map_err(|e| format!("OCR RecognizeAsync failed: {e}"))?;
        let result = async_op
            .get()
            .map_err(|e| format!("OCR wait failed: {e}"))?;

        let lines = result
            .Lines()
            .map_err(|e| format!("OCR Lines failed: {e}"))?;
        let count = lines.Size().unwrap_or(0);
        let mut out_lines = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(line) = lines.GetAt(i) {
                if let Ok(txt) = line.Text() {
                    let s = txt.to_string();
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        out_lines.push(repair_ocr_urls(trimmed));
                    }
                }
            }
        }
        Ok(out_lines.join("\n"))
    }

    fn is_cyrillic_char(c: char) -> bool {
        ('\u{0400}'..='\u{04FF}').contains(&c)
    }

    fn is_cyrillic_vowel(c: char) -> bool {
        matches!(
            c,
            'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я' | 'і' | 'ї' | 'є'
                | 'А' | 'Е' | 'Ё' | 'И' | 'О' | 'У' | 'Ы' | 'Э' | 'Ю' | 'Я' | 'І' | 'Ї' | 'Є'
        )
    }

    fn is_latin_vowel(c: char) -> bool {
        matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
    }

    /// Scores OCR text quality so genuine Russian wins for Russian chats while
    /// garbled all-caps/mixed-script Cyrillic hallucinations on English screens lose to en-US.
    pub(crate) fn score_ocr_result(text: &str) -> i32 {
        let mut score = 0i32;
        let mut clean_cyr_words = 0i32;
        let mut garbage_words = 0i32;

        for raw_tok in text.split_whitespace() {
            let tok = raw_tok.trim_matches(|c: char| !c.is_alphanumeric());
            if tok.is_empty() {
                continue;
            }
            let chars: Vec<char> = tok.chars().collect();
            let cyr = chars.iter().filter(|&&c| is_cyrillic_char(c)).count();
            let lat = chars.iter().filter(|&&c| c.is_ascii_alphabetic()).count();
            let dig = chars.iter().filter(|&&c| c.is_ascii_digit()).count();
            let upper_cyr = chars
                .iter()
                .filter(|&&c| is_cyrillic_char(c) && c.is_uppercase())
                .count();
            let lower_cyr = chars
                .iter()
                .filter(|&&c| is_cyrillic_char(c) && c.is_lowercase())
                .count();
            let lower_lat = chars
                .iter()
                .filter(|&&c| c.is_ascii_lowercase())
                .count();

            // Mixed Cyrillic + Latin inside the same word (e.g. "А0БиПа", "СYН") is classic OCR hallucination
            if cyr > 0 && lat > 0 {
                score -= 14;
                garbage_words += 1;
                continue;
            }
            // Mixed letters + digits inside a non-URL Cyrillic token (e.g. "ВР1ЭРЕАХЕНН9", "НОРОСМ-1")
            if cyr > 0 && dig > 0 && lower_cyr == 0 {
                score -= 12;
                garbage_words += 1;
                continue;
            }

            if cyr > 0 {
                if upper_cyr >= 4 && lower_cyr == 0 {
                    // Long ALL-CAPS Cyrillic token (e.g. "ОРПОМНО", "СИГНАСИЭС", "МОЙОААФО") —
                    // frequently produced when ru OCR reads English text!
                    score -= 8;
                    garbage_words += 1;
                } else if chars.len() >= 3
                    && lower_cyr >= 2
                    && chars.iter().any(|&c| is_cyrillic_vowel(c))
                {
                    // Genuine lowercase Russian/Ukrainian word
                    score += (chars.len() as i32) * 3;
                    clean_cyr_words += 1;
                } else {
                    score += chars.len() as i32;
                }
            } else if lat > 0 {
                if chars.len() >= 3
                    && lower_lat >= 2
                    && chars.iter().any(|&c| is_latin_vowel(c))
                {
                    score += (chars.len() as i32) * 3;
                } else if lat >= 4 && lower_lat == 0 {
                    score += chars.len() as i32;
                } else {
                    score += (chars.len() as i32) * 2;
                }
            }
        }

        // Only award Russian preference bonus when there are genuine lowercase Cyrillic words
        // and low garbage rate (never on English pages turned into ALL-CAPS Cyrillic noise).
        if clean_cyr_words >= 3 && clean_cyr_words > garbage_words * 2 {
            score += 35;
        }

        score
    }

    pub fn run_winrt_ocr_bgra(
        w: u32,
        h: u32,
        bgra: &[u8],
        native_lang: &str,
    ) -> Result<String, String> {
        use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
        use windows::Security::Cryptography::CryptographicBuffer;

        if w < 16 || h < 16 || bgra.len() < (w as usize) * (h as usize) * 4 {
            return Err(crate::models::ui_language().text(
                "Capture area too small for OCR",
                "Область замала для OCR",
                "Zone trop petite pour l’OCR",
                "Область захвата слишком мала для OCR",
            ).to_string());
        }

        let ibuf = CryptographicBuffer::CreateFromByteArray(bgra)
            .map_err(|e| format!("OCR buffer error: {e}"))?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &ibuf,
            BitmapPixelFormat::Bgra8,
            w as i32,
            h as i32,
        )
        .map_err(|e| format!("SoftwareBitmap error: {e}"))?;

        let installed = list_windows_ocr_languages();
        if installed.is_empty() {
            return Err(crate::models::ui_language().text(
                "Install a Windows OCR language pack",
                "Установіть мовний пакет Windows OCR",
                "Installez un module linguistique OCR Windows",
                "В Windows не установлены языковые пакеты OCR",
            ).to_string());
        }

        // Choose candidate OCR recognizers:
        // On multilingual systems (e.g. RU + EN), run both native and English recognizers
        // and pick whichever produces cleaner real-language words (preventing Cyrillic garbage on English pages).
        let native_low = native_lang.to_lowercase();
        let native_match = installed
            .iter()
            .find(|t| t.to_lowercase() == native_low || t.to_lowercase().starts_with(&format!("{native_low}-")))
            .cloned();
        let en_match = installed
            .iter()
            .find(|t| t.to_lowercase().starts_with("en"))
            .cloned();

        let mut candidates: Vec<Option<String>> = Vec::new();
        if let Some(nm) = native_match {
            candidates.push(Some(nm));
        }
        if let Some(em) = en_match {
            if !candidates.iter().any(|c| c.as_deref() == Some(em.as_str())) {
                candidates.push(Some(em));
            }
        }
        if candidates.is_empty() {
            candidates.push(None);
        }

        let mut best_text = String::new();
        let mut best_score = i32::MIN;
        let mut last_err = None;

        for cand in candidates {
            match run_winrt_ocr_with_lang(&bitmap, cand.as_deref()) {
                Ok(text) => {
                    let s = score_ocr_result(&text);
                    if s > best_score {
                        best_score = s;
                        best_text = text;
                    }
                }
                Err(e) => last_err = Some(e),
            }
        }

        if best_score == i32::MIN {
            Err(last_err.unwrap_or_else(|| crate::models::ui_language().text(
                "Windows OCR could not read the text",
                "Windows OCR не розпізнав текст",
                "Windows OCR n’a pas reconnu le texte",
                "Windows OCR не смог распознать текст",
            ).to_string()))
        } else {
            Ok(best_text)
        }
    }

    // ==================== UI AUTOMATION ====================

    struct UiaCapture {
        input_rect: Option<(i32, i32, i32, i32)>,
        draft_text: String,
        messages_text: String,
        had_focused_input: bool,
        password_field: bool,
    }

    fn capture_via_uia(target_hwnd: HWND, win_rect: &RECT, collect_messages: bool) -> UiaCapture {
        use windows::Win32::Foundation::HWND as WinHwnd;
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        };
        use windows::Win32::UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationValuePattern,
            UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
            UIA_ListItemControlTypeId, UIA_TextControlTypeId, UIA_TextPatternId,
            UIA_ValuePatternId,
        };

        let mut out = UiaCapture {
            input_rect: None,
            draft_text: String::new(),
            messages_text: String::new(),
            had_focused_input: false,
            password_field: false,
        };

        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(uia): Result<IUIAutomation, _> =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            else {
                return out;
            };

            // 1. Inspect focused element for bounding rect & existing draft text
            if let Ok(focused) = uia.GetFocusedElement() {
                if focused.CurrentIsPassword().is_ok_and(|value| value.as_bool()) {
                    out.password_field = true;
                    return out;
                }
                if let Ok(r) = focused.CurrentBoundingRectangle() {
                    let w = r.right - r.left;
                    let h = r.bottom - r.top;
                    if w >= 60 && h >= 14 && w <= (win_rect.right - win_rect.left) + 40 {
                        out.input_rect = Some((r.left, r.top, r.right, r.bottom));
                    }
                }

                if let Ok(ct) = focused.CurrentControlType() {
                    if ct == UIA_EditControlTypeId || ct == UIA_DocumentControlTypeId {
                        out.had_focused_input = true;
                    }
                }

                if let Ok(vp) = focused.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
                    if let Ok(val) = vp.CurrentValue() {
                        let s = val.to_string();
                        if !s.is_empty() && s.len() <= 4000 {
                            out.draft_text = s;
                            out.had_focused_input = true;
                        }
                    }
                }

                if out.draft_text.is_empty() {
                    if let Ok(tp) =
                        focused.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    {
                        if let Ok(range) = tp.DocumentRange() {
                            if let Ok(txt) = range.GetText(4000) {
                                let s = txt.to_string();
                                let trimmed = s.trim_matches(['\r', '\n']);
                                if !trimmed.is_empty() && trimmed.len() <= 2500 {
                                    out.draft_text = trimmed.to_string();
                                    out.had_focused_input = true;
                                }
                            }
                        }
                    }
                }
            }

            if !collect_messages {
                return out;
            }

            // 2. Bounded BFS walk over target window's ControlViewWalker (safe cap: 650 nodes / 180ms)
            let Ok(root) = uia.ElementFromHandle(WinHwnd(target_hwnd)) else {
                return out;
            };
            let Ok(walker) = uia.ControlViewWalker() else {
                return out;
            };

            let cutoff_y = out
                .input_rect
                .map(|r| r.1 + 8)
                .unwrap_or_else(|| win_rect.bottom - ((win_rect.bottom - win_rect.top) / 7).max(60));
            let min_y = win_rect.top + 32;
            let (col_left, col_right) = match out.input_rect {
                Some((l, _, r, _)) if (r - l) >= 160 => (l - 80, r + 120),
                _ => (win_rect.left, win_rect.right),
            };

            let started = Instant::now();
            let mut queue = std::collections::VecDeque::new();
            queue.push_back((root, 0u8));
            let mut visited = 0usize;
            let mut collected: Vec<(i32, i32, String)> = Vec::new();

            while let Some((node, depth)) = queue.pop_front() {
                if visited >= 650 || started.elapsed() > Duration::from_millis(180) {
                    break;
                }
                visited += 1;

                if depth > 0 {
                    let ct = node.CurrentControlType().unwrap_or_default();
                    let _ = UIA_ControlTypePropertyId; // keep import clean
                    if ct == UIA_TextControlTypeId
                        || ct == UIA_ListItemControlTypeId
                        || ct == UIA_DocumentControlTypeId
                    {
                        if let Ok(r) = node.CurrentBoundingRectangle() {
                            if r.bottom > min_y
                                && r.top < cutoff_y
                                && r.bottom <= cutoff_y + 18
                                && r.left >= col_left
                                && r.right <= col_right
                                && (r.right - r.left) >= 8
                                && (r.bottom - r.top) >= 8
                            {
                                if let Ok(nm) = node.CurrentName() {
                                    let s = nm.to_string();
                                    let clean = s.trim();
                                    if clean.chars().count() >= 2 && clean.chars().count() <= 800 {
                                        collected.push((r.top, r.left, clean.to_string()));
                                    }
                                }
                            }
                        }
                    }
                }

                if depth < 14 {
                    if let Ok(mut child) = walker.GetFirstChildElement(&node) {
                        let mut siblings = 0usize;
                        loop {
                            queue.push_back((child.clone(), depth + 1));
                            siblings += 1;
                            if siblings >= 80 {
                                break;
                            }
                            match walker.GetNextSiblingElement(&child) {
                                Ok(next) => child = next,
                                Err(_) => break,
                            }
                        }
                    }
                }
            }

            // Sort top-to-bottom, left-to-right and deduplicate adjacent identical snippets
            collected.sort_by_key(|(top, left, _)| (*top / 10, *left));
            let mut lines: Vec<String> = Vec::new();
            for (_, _, txt) in collected {
                if lines.last().map(|l| l == &txt || l.contains(&txt)).unwrap_or(false) {
                    continue;
                }
                lines.push(txt);
            }
            if lines.len() > 35 {
                lines = lines.split_off(lines.len() - 35);
            }
            let joined = lines.join("\n");
            if joined.chars().count() > 3800 {
                let tail: String = joined
                    .chars()
                    .rev()
                    .take(3800)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                out.messages_text = tail;
            } else {
                out.messages_text = joined;
            }
        }

        out
    }

    // ==================== CLIPBOARD & KEY SYNTHESIS ====================

    fn read_clipboard_text() -> Option<String> {
        unsafe {
            for _ in 0..5 {
                if OpenClipboard(std::ptr::null_mut()) != 0 {
                    let h = GetClipboardData(CF_UNICODETEXT);
                    let text = if !h.is_null() {
                        let units = GlobalSize(h) / std::mem::size_of::<u16>();
                        let ptr = GlobalLock(h) as *const u16;
                        if !ptr.is_null() {
                            // A clipboard provider may omit the terminator. Stay inside the allocation.
                            let slice = std::slice::from_raw_parts(ptr, units.min(1_048_576));
                            let s = decode_clipboard_text(slice);
                            GlobalUnlock(h);
                            s
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    CloseClipboard();
                    return text;
                }
                std::thread::sleep(Duration::from_millis(12));
            }
            None
        }
    }

    pub(super) fn decode_clipboard_text(units: &[u16]) -> Option<String> {
        let end = units.iter().position(|&c| c == 0)?;
        String::from_utf16(&units[..end]).ok()
    }

    // Compare while holding the clipboard open to avoid overwriting a newer copy.
    fn write_clipboard_text(owner: HWND, text: &str, expected_sequence: u32) -> Option<u32> {
        if owner.is_null() || text.contains('\0') {
            return None;
        }
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * std::mem::size_of::<u16>();
        unsafe {
            for _ in 0..5 {
                if OpenClipboard(owner) != 0 {
                    if GetClipboardSequenceNumber() != expected_sequence {
                        CloseClipboard();
                        return None;
                    }
                    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
                    if !hmem.is_null() {
                        let dst = GlobalLock(hmem) as *mut u16;
                        if !dst.is_null() {
                            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                            GlobalUnlock(hmem);
                            if EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                                let sequence = GetClipboardSequenceNumber();
                                CloseClipboard();
                                return Some(sequence);
                            }
                        }
                        GlobalFree(hmem);
                    }
                    CloseClipboard();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(12));
            }
            None
        }
    }

    fn key_input(vk: u16, key_up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send_inputs(inputs: &[INPUT]) -> bool {
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            ) == inputs.len() as u32
        }
    }

    fn wait_and_release_modifiers(max_wait_ms: u64) {
        let start = Instant::now();
        let mods = [
            VK_CONTROL as i32,
            VK_LCONTROL as i32,
            VK_RCONTROL as i32,
            VK_SHIFT as i32,
            VK_LSHIFT as i32,
            VK_RSHIFT as i32,
            VK_MENU as i32,
            VK_LMENU as i32,
            VK_RMENU as i32,
        ];
        while start.elapsed() < Duration::from_millis(max_wait_ms) {
            let any_down = mods
                .iter()
                .any(|&vk| unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 });
            if !any_down {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        // Synthesize explicit KEYUP for all modifiers so Ctrl+V isn't corrupted by Shift/Alt
        let ups: Vec<INPUT> = mods.iter().map(|&vk| key_input(vk as u16, true)).collect();
        send_inputs(&ups);
        std::thread::sleep(Duration::from_millis(15));
    }

    fn send_ctrl_key(vk: u16) -> bool {
        let seq = [
            key_input(VK_CONTROL, false),
            key_input(vk, false),
            key_input(vk, true),
            key_input(VK_CONTROL, true),
        ];
        send_inputs(&seq)
    }

    fn try_read_draft_via_clipboard(hwnd: HWND, owner: HWND) -> String {
        if owner.is_null() || unsafe { GetForegroundWindow() } != hwnd {
            return String::new();
        }
        wait_and_release_modifiers(340);
        let before = unsafe { GetClipboardSequenceNumber() };
        let saved = read_clipboard_text();
        // Never replace an image/file clipboard just to probe an empty input.
        if (saved.is_none() && unsafe { CountClipboardFormats() } > 0)
            || unsafe { GetForegroundWindow() } != hwnd
            || !send_ctrl_key(b'A' as u16)
        {
            return String::new();
        }
        std::thread::sleep(Duration::from_millis(35));
        if unsafe { GetForegroundWindow() } != hwnd
            || unsafe { GetClipboardSequenceNumber() } != before
            || !send_ctrl_key(b'C' as u16)
        {
            return String::new();
        }
        std::thread::sleep(Duration::from_millis(75));

        let after = unsafe { GetClipboardSequenceNumber() };
        if after == before || unsafe { GetForegroundWindow() } != hwnd {
            return String::new();
        }
        let Some(copied) = read_clipboard_text() else { return String::new() };
        if write_clipboard_text(owner, saved.as_deref().unwrap_or(""), after).is_none()
            || copied.trim().is_empty()
        {
            return String::new();
        }
        // Guard against accidentally selecting an entire webpage / huge document
        if copied.chars().count() > 1500 || copied.lines().count() > 15 {
            return String::new();
        }
        copied
    }

    fn focus_hwnd(hwnd: HWND) {
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            let cur_tid = GetCurrentThreadId();
            let fg = GetForegroundWindow();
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
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if target_tid != 0 && target_tid != cur_tid {
                AttachThreadInput(cur_tid, target_tid, 0);
            }
            if fg_tid != 0 && fg_tid != cur_tid {
                AttachThreadInput(cur_tid, fg_tid, 0);
            }
        }
    }

    pub fn restore_target_focus(target_hwnd: isize) {
        if target_hwnd != 0 {
            focus_hwnd(target_hwnd as HWND);
        }
    }

    pub fn paste_text_to_hwnd(
        target_hwnd: isize,
        clipboard_owner: isize,
        text: &str,
        replace_existing: bool,
    ) -> Result<(), String> {
        if target_hwnd == 0 {
            return Err(crate::models::ui_language().text(
                "Original window not found",
                "Початкове вікно не знайдено",
                "Fenêtre initiale introuvable",
                "Исходное окно не найдено",
            ).to_string());
        }
        let hwnd = target_hwnd as HWND;
        wait_and_release_modifiers(300);
        focus_hwnd(hwnd);
        std::thread::sleep(Duration::from_millis(75));

        if unsafe { GetForegroundWindow() } != hwnd {
            return Err(crate::models::ui_language().text("The original window lost focus", "Початкове вікно втратило фокус", "La fenêtre initiale a perdu le focus", "Исходное окно потеряло фокус").into());
        }
        let before = unsafe { GetClipboardSequenceNumber() };
        let saved_clip = read_clipboard_text();
        let owner = clipboard_owner as HWND;
        let Some(ours) = write_clipboard_text(owner, text, before) else {
            return Err(crate::models::ui_language().text(
                "Could not copy text to the clipboard",
                "Не вдалося скопіювати текст у буфер обміну",
                "Impossible de copier du texte dans le presse-papiers",
                "Не удалось записать текст в буфер обмена",
            ).to_string());
        };

        let send_to_target = |key: u8| {
            (unsafe { GetForegroundWindow() == hwnd && GetClipboardSequenceNumber() == ours })
                && send_ctrl_key(key as u16)
        };
        let selected = !replace_existing || send_to_target(b'A');
        if replace_existing && selected {
            std::thread::sleep(Duration::from_millis(35));
        }
        let pasted = selected && send_to_target(b'V');
        if pasted {
            // Give Electron/WebView2/Qt time to consume the paste.
            std::thread::sleep(Duration::from_millis(220));
        }
        let _ = write_clipboard_text(owner, saved_clip.as_deref().unwrap_or(""), ours);
        if !pasted {
            return Err(crate::models::ui_language().text(
                "Could not paste. Check the original window and clipboard.",
                "Не вдалося вставити текст. Перевірте початкове вікно й буфер обміну.",
                "Collage impossible. Vérifiez la fenêtre initiale et le presse-papiers.",
                "Не удалось вставить текст. Проверьте исходное окно и буфер обмена.",
            ).to_string());
        }
        Ok(())
    }

    fn get_caret_screen_point(hwnd: HWND) -> Option<(i32, i32)> {
        unsafe {
            let tid = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
            if tid == 0 {
                return None;
            }
            let mut gti: GUITHREADINFO = std::mem::zeroed();
            gti.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if GetGUIThreadInfo(tid, &mut gti) == 0 || gti.hwndCaret.is_null() {
                return None;
            }
            let r = gti.rcCaret;
            if r.left == 0 && r.top == 0 && r.right == 0 && r.bottom == 0 {
                return None;
            }
            let mut pt = POINT { x: r.left, y: r.top };
            if ClientToScreen(gti.hwndCaret, &mut pt) != 0 {
                Some((pt.x, pt.y))
            } else {
                None
            }
        }
    }

    pub fn capture_active_window_context(
        clipboard_owner: isize,
        ocr_mode: OcrMode,
        always_use_ocr: bool,
        native_lang: &str,
    ) -> Option<CapturedContext> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return None;
        }

        let app_title = get_window_title(hwnd);
        let monitor_rect = get_monitor_rect_for_hwnd(hwnd);

        let mut win_rect: RECT = unsafe { std::mem::zeroed() };
        let has_rect = unsafe { GetWindowRect(hwnd, &mut win_rect) != 0 };
        if !has_rect {
            win_rect = RECT {
                left: monitor_rect.0,
                top: monitor_rect.1,
                right: monitor_rect.0 + monitor_rect.2,
                bottom: monitor_rect.1 + monitor_rect.3,
            };
        }

        // Clamp window rect to its monitor bounds
        let wl = win_rect.left.max(monitor_rect.0);
        let wt = win_rect.top.max(monitor_rect.1);
        let wr = win_rect.right.min(monitor_rect.0 + monitor_rect.2);
        let wb = win_rect.bottom.min(monitor_rect.1 + monitor_rect.3);
        let ww = (wr - wl).max(16);
        let wh = (wb - wt).max(16);

        // Stop before a screenshot or clipboard probe if UIA identifies a password field.
        let uia = capture_via_uia(hwnd, &win_rect, !always_use_ocr);
        if uia.password_field || unsafe { GetForegroundWindow() } != hwnd {
            return None;
        }
        let full_capture = capture_screen_bgra(wl, wt, ww, wh);
        let caret_pt = get_caret_screen_point(hwnd);
        let mut draft_text = uia.draft_text;
        if draft_text.is_empty() && (uia.had_focused_input || caret_pt.is_some()) {
            draft_text = try_read_draft_via_clipboard(hwnd, clipboard_owner as HWND);
        }
        let has_initial_draft = !draft_text.trim().is_empty();

        // Crop above the input field and exclude the messenger sidebar.
        let title_low = app_title.to_lowercase();
        let is_split_messenger = title_low.contains("viber")
            || title_low.contains("telegram")
            || title_low.contains("whatsapp")
            || title_low.contains("teams")
            || title_low.contains("discord")
            || title_low.contains("slack");

        let (crop_l, crop_t, crop_r, crop_b) = match uia.input_rect {
            Some((il, it, ir, _)) if (ir - il) >= 160 && it > wt + 80 => (
                (il - 16).max(wl),
                (wt + 44).min(it - 40),
                (ir + 24).min(wr),
                (it - 4).min(wb),
            ),
            _ => {
                let left = if is_split_messenger && ww >= 680 {
                    // Exclude left chat-list sidebar (roughly 42% on portrait 1200px, capped at 520px on 4K)
                    let sidebar = ((ww * 42) / 100).clamp(280, 520);
                    (wl + sidebar).min(wr - 240)
                } else if let Some((cx, _)) = caret_pt {
                    if cx > wl + (ww / 4) && cx < wr - 200 {
                        (cx - 48).max(wl)
                    } else {
                        wl
                    }
                } else {
                    wl
                };
                let bottom = match caret_pt {
                    Some((_, cy)) if cy > wt + 100 && cy < wb => cy - 10,
                    _ => wb - 72,
                };
                (left, (wt + 58).min(bottom - 60), wr, bottom.max(wt + 120))
            }
        };

        let cropped_bgra = full_capture.as_ref().map(|(sw, sh, data)| {
            let rx = (crop_l - wl).max(0) as u32;
            let ry = (crop_t - wt).max(0) as u32;
            let rw = (crop_r - crop_l).max(32) as u32;
            let rh = (crop_b - crop_t).max(32) as u32;
            crop_bgra(*sw, *sh, data, rx, ry, rw, rh)
        });

        let screenshot_png_b64 = cropped_bgra
            .as_ref()
            .and_then(|(cw, ch, buf)| encode_bgra_to_png_base64(*cw, *ch, buf));

        let uia_enough = !always_use_ocr && uia.messages_text.chars().count() >= 25;

        let (capture_method, raw_context, ocr_warning) = if uia_enough {
            ("uia".to_string(), uia.messages_text, None)
        } else if ocr_mode == OcrMode::VisionLlm {
            if screenshot_png_b64.is_some() {
                ("vision_llm".to_string(), uia.messages_text, None)
            } else {
                (
                    "none".to_string(),
                    uia.messages_text,
                    Some(crate::models::ui_language().text(
                "Could not capture the chat area",
                "Не вдалося захопити область чату",
                "Impossible de capturer la conversation",
                "Не удалось захватить скриншот области чата",
            ).to_string()),
                )
            }
        } else if let Some((cw, ch, ref buf)) = cropped_bgra {
            match run_winrt_ocr_bgra(cw, ch, buf, native_lang) {
                Ok(ocr_txt) if !ocr_txt.trim().is_empty() => {
                    ("windows_ocr".to_string(), ocr_txt, None)
                }
                Ok(_) => (
                    if uia.messages_text.is_empty() {
                        "none"
                    } else {
                        "uia"
                    }
                    .to_string(),
                    uia.messages_text,
                    Some(crate::models::ui_language().text(
                "No text found above the input field",
                "Над полем введення немає тексту",
                "Aucun texte au-dessus du champ de saisie",
                "OCR не нашёл текста над полем ввода",
            ).to_string()),
                ),
                Err(err) => (
                    if uia.messages_text.is_empty() {
                        "none"
                    } else {
                        "uia"
                    }
                    .to_string(),
                    uia.messages_text,
                    Some(err),
                ),
            }
        } else {
            (
                "none".to_string(),
                uia.messages_text,
                Some(crate::models::ui_language().text(
                "Could not capture the screen",
                "Не вдалося захопити екран",
                "Impossible de capturer l’écran",
                "Не удалось захватить экран",
            ).to_string()),
            )
        };

        if unsafe { GetForegroundWindow() } != hwnd {
            return None;
        }
        Some(CapturedContext {
            target_hwnd: hwnd as isize,
            monitor_rect,
            app_title,
            capture_method,
            raw_context,
            draft_text,
            has_initial_draft,
            screenshot_png_b64,
            ocr_warning,
        })
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;
    pub struct HotkeyController;
    impl HotkeyController {
        pub fn start<F>(_enabled: bool, _hotkey: String, _on_trigger: F) -> Self
        where
            F: Fn() + Send + Sync + 'static,
        {
            Self
        }
        pub fn update(&self, _enabled: bool, _hotkey: &str) {}
    }
    pub fn show_fullscreen_overlay(_hwnd: *mut core::ffi::c_void, _x: i32, _y: i32, _w: i32, _h: i32) {}
    pub fn list_windows_ocr_languages() -> Vec<String> {
        Vec::new()
    }
    pub fn capture_active_window_context(
        _clipboard_owner: isize,
        _ocr_mode: OcrMode,
        _always_use_ocr: bool,
        _native_lang: &str,
    ) -> Option<CapturedContext> {
        None
    }
    pub fn restore_target_focus(_target_hwnd: isize) {}
    pub fn paste_text_to_hwnd(_target_hwnd: isize, _clipboard_owner: isize, _text: &str, _replace_existing: bool) -> Result<(), String> {
        Err("Not supported on this OS".to_string())
    }
}

pub use imp::{
    capture_active_window_context, list_windows_ocr_languages, paste_text_to_hwnd,
    restore_target_focus, show_fullscreen_overlay, HotkeyController,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_global_hotkey_strings() {
        let (mods, vk) = parse_hotkey_string("Ctrl+Alt+Shift+Enter").unwrap();
        assert_eq!(vk, 0x0D);
        assert_eq!(mods, 0x4000 | 0x0002 | 0x0001 | 0x0004);

        let (mods2, vk2) = parse_hotkey_string("Ctrl+Shift+Space").unwrap();
        assert_eq!(vk2, 0x20);
        assert_eq!(mods2, 0x4000 | 0x0002 | 0x0004);

        let (mods3, vk3) = parse_hotkey_string("Alt+K").unwrap();
        assert_eq!(vk3, b'K' as u32);
        assert_eq!(mods3, 0x4000 | 0x0001);

        assert!(parse_hotkey_string("Enter").is_err());
        assert!(parse_hotkey_string("Ctrl+Alt").is_err());
    }

    #[test]
    fn repairs_common_ocr_url_typos() {
        assert_eq!(
            repair_ocr_urls("Check bgps://qithub.com/user/repo and bgps://welockai.com"),
            "Check https://github.com/user/repo and https://welockai.com"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn clipboard_text_must_be_terminated_within_the_allocation() {
        assert_eq!(imp::decode_clipboard_text(&[]), None);
        assert_eq!(imp::decode_clipboard_text(&[65, 66]), None);
        assert_eq!(imp::decode_clipboard_text(&[0xd800, 0]), None);
        let units: Vec<u16> = "Привіт 🙂\0old data".encode_utf16().collect();
        assert_eq!(imp::decode_clipboard_text(&units).as_deref(), Some("Привіт 🙂"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn lists_installed_windows_ocr_languages() {
        let langs = list_windows_ocr_languages();
        assert!(!langs.is_empty(), "Expected at least one Windows OCR language");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn ocr_scorer_prefers_clean_english_over_garbled_cyrillic_and_real_russian_over_latin() {
        let garbled_ru = "ОРПОМНО± ЧНСК\"60. А0БиПа и ЧНИКЬБАННА СИГНАСИЭС ВР1ЭРЕАХЕНН9";
        let clean_en = "Hello Vladimir, quick question about building remote engineering teams!";
        assert!(imp::score_ocr_result(clean_en) > imp::score_ocr_result(garbled_ru));

        let real_ru = "Привет! Как дела? Давай созвонимся завтра в четыре часа.";
        let latin_garble = "Npnbet! Kak gela? Aaban co3bonnmcR";
        assert!(imp::score_ocr_result(real_ru) > imp::score_ocr_result(latin_garble));
    }
}
