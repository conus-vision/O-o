"""Check interface defaults, dismissal and saved choices in the production UI."""
from functools import partial
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from playwright.sync_api import expect, sync_playwright
from composer_smoke import Handler, MOCK


BRIDGE = MOCK + """
state.config.preferences = {theme: 'light', soundEnabled: true, volume: 0.5};
const saved = localStorage.getItem('language');
if (saved) state.config.preferences.language = saved;
const originalInvoke = window.__TAURI_INTERNALS__.invoke;
window.recoverState = () => listeners['o-o://state']({payload: structuredClone(state)});
window.__TAURI_INTERNALS__.invoke = async (command, args) => {
  if (command === 'get_state' && location.search === '?late') throw 'Initial snapshot failed';
  if (command === 'update_preferences') {
    const prefs = args.preferences;
    pending.writes.push(prefs.language);
    state.config.preferences = prefs;
    localStorage.setItem('language', prefs.language);
    return structuredClone(state);
  }
  return originalInvoke(command, args);
};
"""


def exercise(page, url):
    errors = []
    page.on("pageerror", lambda err: errors.append(str(err)))
    page.add_init_script(script=BRIDGE)
    page.set_default_timeout(4000)
    page.goto(url)
    # The simulated Windows/browser locale is Russian. This is a fresh profile.
    page.get_by_role("button", name="General", exact=True).click()
    trigger = page.locator(".locale-trigger")
    options = page.get_by_role("listbox")
    expect(trigger).to_have_accessible_name("Language")
    expect(trigger).to_have_text("English")
    trigger.click()
    expect(options.get_by_role("option")).to_have_text(["English", "Українська", "Français", "Русский"])
    page.locator(".brand-name").click()
    expect(options).to_have_count(0)
    trigger.click()
    trigger.click()
    expect(options).to_have_count(0)
    trigger.press("ArrowDown")
    expect(options).to_be_visible()
    trigger.press("Escape")
    expect(options).to_have_count(0)
    trigger.click()
    page.keyboard.press("Tab")
    expect(options).to_have_count(0)
    trigger.click()
    page.evaluate("window.dispatchEvent(new Event('blur'))")
    expect(options).to_have_count(0)
    trigger.click()
    page.get_by_role("option", name="English").click()
    expect(options).to_have_count(0)
    expect(trigger).to_have_text("English")
    assert page.evaluate("pending.writes") == []

    trigger.click()
    page.get_by_role("option", name="Русский").click()
    expect(trigger).to_have_text("Русский")
    expect(options).to_have_count(0)
    expect(page.locator("html")).to_have_attribute("lang", "ru")
    assert page.evaluate("pending.writes") == ["ru"]
    page.reload()
    page.get_by_role("button", name="Общие", exact=True).click()
    expect(trigger).to_have_accessible_name("Язык")
    expect(trigger).to_have_text("Русский")
    trigger.click()
    page.locator(".panel-title").first.click()
    expect(options).to_have_count(0)
    assert page.evaluate("pending.writes") == []
    trigger.press("Home")
    trigger.press("Enter")
    expect(trigger).to_have_text("English")
    expect(options).to_have_count(0)
    assert page.evaluate("pending.writes") == ["en"]
    # A later valid snapshot supersedes the initial error, but ordinary action errors stay separate.
    page.goto(url + "?late")
    expect(page.locator(".error-banner")).to_have_text("Initial snapshot failed")
    page.evaluate("recoverState()")
    expect(page.locator(".app-shell")).to_be_visible()
    expect(page.locator(".error-banner")).to_have_count(0)
    assert not errors, errors
    print("Language checks passed for English defaults, dismissal, keyboard input and saved choices")


if __name__ == "__main__":
    dist = Path(__file__).resolve().parents[1] / "dist"
    with ThreadingHTTPServer(("127.0.0.1", 0), partial(Handler, directory=str(dist))) as server:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            with sync_playwright() as pw:
                browser = pw.chromium.launch()
                page = browser.new_page(locale="ru-RU", viewport={"width": 420, "height": 480})
                exercise(page, f"http://127.0.0.1:{server.server_port}/")
                browser.close()
        finally:
            server.shutdown()
