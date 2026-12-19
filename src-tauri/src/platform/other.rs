use std::collections::HashSet;
use sysinfo::{ProcessesToUpdate, System};

use crate::models::MessengerId;
use crate::platform::OsScanOutput;

pub fn scan_other(_enabled_auto_messengers: &HashSet<MessengerId>, lang: crate::models::Language) -> OsScanOutput {
    let mut out = OsScanOutput::default();
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    for process in sys.processes().values() {
        let name = process.name().to_string_lossy().to_lowercase();
        if name.contains("whatsapp") {
            out.running_apps.insert(MessengerId::Whatsapp);
        } else if name.contains("viber") {
            out.running_apps.insert(MessengerId::Viber);
        } else if name.contains("telegram") {
            out.running_apps.insert(MessengerId::Telegram);
        } else if name.contains("teams") {
            out.running_apps.insert(MessengerId::Teams);
        } else if name.contains("mail") || name.contains("chrome") || name.contains("firefox") || name.contains("safari") {
            out.running_apps.insert(MessengerId::Gmail);
        }
    }

    #[cfg(target_os = "macos")]
    {
        let msg = lang.text(
            "macOS restricts reading notifications from other apps — use Pro mode (API) or Mobile Bridge.",
            "На macOS використовуйте API або вебхук.",
            "Sous macOS, utilisez l’API ou le webhook.",
            "На macOS система блокирует чтение чужих уведомлений — используйте Pro-режим (API) или Мобильный мост.",
        );
        for id in MessengerId::PRIMARY {
            out.notes.insert(id, msg.to_string());
        }
    }

    #[cfg(target_os = "linux")]
    {
        let msg = lang.text(
            "Linux: D-Bus notification listener is coming next; Pro connectors and Webhook are available now.",
            "На Linux використовуйте API або вебхук.",
            "Sous Linux, utilisez l’API ou le webhook.",
            "Linux: D-Bus слушатель уведомлений подключается в следующем релизе; доступны Pro-коннекторы и Webhook.",
        );
        for id in MessengerId::PRIMARY {
            out.notes.insert(id, msg.to_string());
        }
    }

    out
}

pub fn open_messenger_other(messenger: MessengerId) -> Result<(), String> {
    let target = match messenger {
        MessengerId::Whatsapp => "whatsapp://",
        MessengerId::Viber => "viber://",
        MessengerId::Telegram => "tg://",
        MessengerId::Teams => "msteams://",
        MessengerId::Gmail => "https://mail.google.com",
        MessengerId::Custom => return Ok(()),
    };

    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(target_os = "macos"))]
    let cmd = "xdg-open";

    std::process::Command::new(cmd)
        .arg(target)
        .spawn()
        .map_err(|e| format!("Failed to open {target}: {e}"))?;
    Ok(())
}
