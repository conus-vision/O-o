"""Verify both ways to open About after npm run build, using a simulated Tauri bridge."""
from functools import partial
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from playwright.sync_api import expect, sync_playwright
from composer_smoke import Handler, MOCK


BRIDGE = MOCK + """
state.appVersion = '9.8.7-alpha.4';
window.listensForAlerts = () => Boolean(listeners['o-o://alert']);
window.setLocale = (language, theme) => {
  Object.assign(state.config.preferences, {language, theme});
  listeners['o-o://state']({payload: structuredClone(state)});
};
const bridge = window.__TAURI_INTERNALS__;
bridge.metadata = {currentWindow: {label: 'about'}};
const invoke = bridge.invoke;
bridge.invoke = (name, args) => {
  if (name === 'plugin:window|close') {
    document.body.dataset.closed = args.label;
    return Promise.resolve();
  }
  return invoke(name, args);
};
"""


def exercise(page, url):
    errors = []
    page.on("pageerror", lambda err: errors.append(str(err)))
    page.add_init_script(script=BRIDGE)
    page.set_default_timeout(5000)
    for standalone in (True, False):
        page.set_viewport_size({"width": 368, "height": 248} if standalone else {"width": 420, "height": 480})
        page.goto(url + ("?view=about" if standalone else ""))
        if not standalone:
            page.get_by_role("button", name="About", exact=True).click()
        dialog = page.get_by_role("dialog")
        expect(dialog).to_be_visible()
        assert page.evaluate("listensForAlerts()") == (not standalone)
        if standalone:
            assert page.evaluate("document.activeElement.tagName !== 'A'")
            expect(page.locator(".app-shell")).to_have_count(0)
        for language, label in (("en", "About"), ("ru", "О программе"), ("uk", "Про програму"), ("fr", "À propos")):
            for theme in ("dark", "light"):
                page.evaluate("args => setLocale(...args)", [language, theme])
                expect(dialog).to_have_accessible_name(label)
                expect(page.locator("html")).to_have_attribute("data-theme", theme)
                expect(dialog.locator("h1")).to_have_text("O!o!")
                expect(dialog.locator("header")).to_contain_text("9.8.7-alpha.4")
                expect(dialog.locator("p")).to_contain_text("Gmail")
                expect(dialog.locator("dd")).to_have_text(["Conus Vision", "Volodymyr Moskvin", "info@conus.vision"])
                expect(dialog.get_by_role("link")).to_have_attribute("href", "mailto:info@conus.vision")
                assert dialog.evaluate("d => d.scrollWidth <= d.clientWidth && d.scrollHeight <= d.clientHeight"), (label, theme)
        if standalone:
            page.evaluate("window.dispatchEvent(new Event('blur'))")
            dialog.locator("header").click()
            page.keyboard.press("Enter")
            expect(dialog).to_be_visible()
            assert page.locator("body").get_attribute("data-closed") is None
        page.keyboard.press("Escape")
        if standalone:
            expect(page.locator("body")).to_have_attribute("data-closed", "about")
            page.evaluate("delete document.body.dataset.closed")
            dialog.get_by_role("button").click()
            expect(page.locator("body")).to_have_attribute("data-closed", "about")
        else:
            expect(dialog).to_have_count(0)
            expect(page.locator(".app-shell")).to_be_visible()
            page.get_by_role("button", name="À propos", exact=True).click()
            dialog.get_by_role("button").click()
            expect(dialog).to_have_count(0)
    assert not errors, errors
    print("About checks passed for tray and Settings, 4 languages and both themes")


if __name__ == "__main__":
    dist = Path(__file__).resolve().parents[1] / "dist"
    with ThreadingHTTPServer(("127.0.0.1", 0), partial(Handler, directory=str(dist))) as server:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            with sync_playwright() as pw:
                browser = pw.chromium.launch()
                exercise(browser.new_page(), f"http://127.0.0.1:{server.server_port}/")
                browser.close()
        finally:
            server.shutdown()
