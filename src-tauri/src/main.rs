#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    o_o_lib::run();
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "Opens a real WebView2 window on the Windows desktop"]
fn about_window_lifecycle() {
    use std::{thread, time::Duration};
    use tauri::Manager;

    // Use the real main WebView2 environment without starting any notifier services.
    let mut context = tauri::generate_context!();
    let config = context.config_mut();
    config.identifier.push_str(".about-test");
    config.build.dev_url = None;
    config.app.windows.retain(|win| win.label == "main");
    let (tx, rx) = std::sync::mpsc::channel();
    let app = tauri::Builder::default()
        .any_thread()
        .setup(move |app| {
            let handle = app.handle().clone();
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    for _ in 0..2 {
                        o_o_lib::show_about_window(&handle);
                        thread::sleep(Duration::from_secs(2));
                        let about = handle.get_webview_window("about").expect("About was destroyed");
                        assert!(about.is_visible().unwrap());
                        assert!(about.title().unwrap().starts_with("O!o!"));
                        o_o_lib::show_about_window(&handle);
                        assert_eq!(handle.webview_windows().len(), 2);
                        assert!(!handle.get_webview_window("main").unwrap().is_visible().unwrap());
                        about.close().unwrap();
                        thread::sleep(Duration::from_millis(500));
                        assert!(!handle
                            .get_webview_window("about")
                            .is_some_and(|win| win.is_visible().unwrap()));
                    }
                }));
                tx.send(result).unwrap();
                handle.exit(0);
            });
            Ok(())
        })
        .build(context)
        .unwrap();
    assert_eq!(app.run_return(|_, _| {}), 0);
    rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
}
