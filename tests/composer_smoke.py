"""Run after npm run build with Python Playwright and Chromium installed."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from playwright.sync_api import expect, sync_playwright


class Handler(SimpleHTTPRequestHandler):
    extensions_map = {".js": "text/javascript", ".css": "text/css"}

    def log_message(self, *args):
        pass


# Only synthetic sessions. Nothing touches the native clipboard, a real chat or an LLM.
MOCK = """
const state = {
  items: [], summary: {totalUnread: 0, vipUnread: 0, byMessenger: {}},
  config: {
    rules: [],
    preferences: { language: 'en', theme: 'dark' },
    ai: {
      enabled: true, nativeLanguage: 'en', autocompleteEnabled: true, autocompleteDelayMs: 420,
      provider: 'ollama', ollamaUrl: 'http://localhost:11434', ollamaModel: 'chosen',
      hotkey: 'Ctrl+Alt+Shift+Enter', ocrMode: 'windows_ocr', enterBehavior: 'newline'
    }
  }
};
const callbacks = [], listeners = {};
window.pending = { analyze: [], autocomplete: [], submit: [], cancel: [], models: [], writes: [] };
let session = null;
window.openChat = (id, draftText = '', rawContext = '', hasScreenshot = false) => {
  session = id && { sessionId: id, draftText, rawContext, captureMethod: 'uia', appTitle: id, hasScreenshot };
  listeners['o-o://composer']({payload: null});
};
window.auto = enabled => {
  state.config.ai.autocompleteEnabled = enabled;
  listeners['o-o://state']({payload: structuredClone(state)});
};
window.__TAURI_INTERNALS__ = {
  transformCallback: fn => callbacks.push(fn) - 1,
  invoke: async (name, args) => {
    if (name === 'plugin:event|listen') {
      listeners[args.event] = callbacks[args.handler];
      return args.handler;
    }
    if (name === 'get_state') return structuredClone(state);
    if (name === 'list_ocr_languages') return [];
    if (name === 'fetch_ollama_models') {
      return new Promise(resolve => pending.models.push({args, resolve}));
    }
    if (name === 'update_ai_config') {
      pending.writes.push(args.ai);
      state.config.ai = args.ai;
      return structuredClone(state);
    }
    if (name === 'get_composer_session') return session;
    if (name === 'composer_cancel') {
      pending.cancel.push(args.sessionId);
      if (session?.sessionId === args.sessionId) session = null;
      return;
    }
    const queue = pending[name.replace('composer_', '')];
    if (!queue) throw Error(name);
    return new Promise((resolve, reject) => queue.push({args, resolve, reject}));
  }
};
window.ready = () => Boolean(listeners['o-o://composer']);
window.analyzed = lang => ({
  detectedLanguage: lang, needsTranslation: false,
  messages: [{id: 'm-0', original: 'Hello', detectedLang: lang}]
});
"""


def exercise(page, url):
    errors = []
    page.on("pageerror", lambda err: errors.append(str(err)))
    page.set_default_timeout(4000)
    page.clock.install()
    page.add_init_script(script=MOCK)
    page.goto(url + "?view=composer")
    page.wait_for_function("ready()")
    run = page.evaluate
    advance = page.clock.fast_forward
    editor = page.locator("textarea")
    ghost = page.locator(".c-mirror-ghost")
    target = page.locator(".c-lang-badge-btn")

    run("openChat('first', 'Hel', 'Hello')")
    expect(editor).to_have_value("Hel")
    run("pending.analyze[0].resolve(analyzed('en'))")
    expect(page.locator(".c-msg-body")).to_have_text("Hello")
    expect(target).to_contain_text("EN")
    advance(500)
    assert run("pending.autocomplete[0].args.sessionId") == "first"
    editor.fill("Bon")
    run("pending.autocomplete[0].resolve({suggestions:['lo']})")
    advance(40)
    expect(ghost).to_have_count(0)
    advance(500)
    assert run("pending.autocomplete[1].args.draft") == "Bon"
    run("pending.autocomplete[1].resolve({suggestions:['jour','soir']})")
    expect(ghost).to_have_text("jour")
    editor.press("Control+ArrowDown")
    expect(ghost).to_have_text("soir")
    editor.press("Tab")
    expect(editor).to_have_value("Bonsoir")
    advance(500)
    run("pending.autocomplete[2].resolve({suggestions:[' !']})")
    expect(ghost).to_have_text(" !")
    editor.press("Home")
    editor.press("Tab")
    expect(editor).to_have_value("Bonsoir")
    editor.press("End")
    advance(500)
    run("auto(false)")
    run("pending.autocomplete.at(-1).resolve({suggestions:[' stale']})")
    advance(500)
    expect(ghost).to_have_count(0)
    editor.press("Control+Enter")
    assert run("pending.submit[0].args.translateTo") is None
    run("pending.submit[0].resolve()")
    expect(editor).to_have_count(0)
    run("auto(true)")
    count = run("pending.autocomplete.length")
    advance(1000)
    assert run("pending.autocomplete.length") == count

    run("openChat('second', 'Привіт', 'Hello')")
    target.click()
    page.locator(".c-lang-menu-item").filter(has_text="French").click()
    run("pending.analyze[1].resolve(analyzed('uk'))")
    expect(page.locator(".c-msg-body")).to_have_text("Hello")
    expect(target).to_contain_text("FR")
    editor.press("Control+Shift+Enter")
    assert run("pending.submit[1].args.translateTo") == "fr"
    editor.press("Escape")
    expect(editor).to_have_count(0)
    assert run("pending.cancel") == ["second"]
    run("openChat('third', 'New')")
    expect(editor).to_have_value("New")
    expect(target).to_contain_text("EN")
    run("pending.submit[1].reject('old translation error')")
    advance(30)
    expect(page.locator(".c-inline-err")).to_have_count(0)
    editor.press("Control+Enter")
    run("pending.submit[2].reject('paste failed')")
    expect(page.locator(".c-inline-err")).to_have_text("paste failed")
    expect(editor).to_have_value("New")

    run("openChat('fourth', '', 'Hi')")
    expect(page.locator(".c-loading-row")).to_have_count(1)
    run("openChat(null)")
    expect(editor).to_have_count(0)
    count = run("pending.autocomplete.length")
    run("pending.analyze[2].resolve(analyzed('de'))")
    advance(1000)
    assert run("pending.autocomplete.length") == count

    # An offline model must not destroy the draft or make the chat unreadable.
    run("openChat('offline', 'Draft', 'Hello', true)")
    expect(editor).to_have_value("Draft")
    run("pending.analyze.at(-1).reject('Ollama is unavailable at http://127.0.0.1:11434')")
    expect(page.get_by_role("alert")).to_contain_text("11434")
    expect(page.locator(".c-msg-body")).to_have_text("Hello")
    editor.fill("Draft edited offline")
    page.get_by_role("button", name="Retry analysis").click()
    assert run("pending.analyze.length") == 5
    assert run("pending.analyze.at(-1).args.sessionId") == "offline"
    assert not run("pending.analyze.at(-1).args.forceVision")
    run("pending.analyze.at(-1).resolve(analyzed('en'))")
    expect(page.get_by_role("alert")).to_have_count(0)
    expect(editor).to_have_value("Draft edited offline")
    expect(page.locator(".c-msg-body")).to_have_text("Hello")

    # An explicit vision request should retry in the same mode.
    page.get_by_title("Scan chat region via Vision LLM").click()
    run("pending.analyze.at(-1).reject('Ollama timed out')")
    page.get_by_role("button", name="Retry analysis").click()
    assert run("pending.analyze.length") == 7
    assert run("pending.analyze.at(-1).args.forceVision")
    run("pending.analyze.at(-1).resolve(analyzed('en'))")
    expect(page.get_by_role("alert")).to_have_count(0)
    expect(editor).to_have_value("Draft edited offline")

    # A late discovery response must not switch back to the previous URL or model.
    page.goto(url)
    page.locator(".tab-btn").nth(3).click()
    advance(500)
    assert run("pending.models[0].args.baseUrl") == "http://localhost:11434"
    page.locator("input[value='http://localhost:11434']").fill("http://localhost:11435")
    advance(500)
    assert run("pending.models[1].args.baseUrl") == "http://localhost:11435"
    run("pending.models[1].resolve(['other:latest'])")
    models = page.locator("select").filter(has=page.locator("option[value='other:latest']"))
    expect(models).to_have_value("chosen")
    run("pending.models[0].resolve(['stale'])")
    advance(100)
    expect(models).to_have_value("chosen")
    assert run("pending.writes.length") == 1
    assert not errors, errors
    print("Composer smoke checks passed")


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
