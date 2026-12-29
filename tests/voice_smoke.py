"""Run after npm run build. Pass a speech sample and optionally a local asset directory."""
import argparse
import base64
import re
from functools import partial
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from playwright.sync_api import expect, sync_playwright
from composer_smoke import Handler, MOCK


# The only audio source in these checks is an in-memory media stream.
MEDIA = """
window.mode = 'speech';
window.calls = 0;
window.tracks = [];
navigator.mediaDevices.getUserMedia = async () => {
  calls++;
  if (mode === 'denied') throw new DOMException('Denied', 'NotAllowedError');
  const sink = audio.createMediaStreamDestination();
  tracks.push(...sink.stream.getTracks());
  if (mode === 'late') return new Promise(resolve => {
    window.grant = () => resolve(sink.stream);
    document.body.dataset.mic = 'waiting';
  });
  if (mode === 'speech') {
    const source = audio.createBufferSource();
    source.buffer = clip;
    source.connect(sink);
    source.onended = () => document.body.dataset.mic = 'ended';
    source.start(audio.currentTime + 0.35);
  }
  return sink.stream;
};
"""


def exercise(page, url, args):
    errors, requests = [], []
    page.on("pageerror", lambda err: errors.append(str(err)))
    page.on("console", lambda msg: print(msg.text) if msg.type == "error" else None)
    page.set_default_timeout(15000)
    page.add_init_script(script=MOCK + MEDIA)

    def serve(route):
        requests.append(route.request.url)
        if args.assets:
            route.fulfill(path=args.assets / route.request.url.split("/")[-1],
                          headers={"Access-Control-Allow-Origin": "*"})
        else:
            route.continue_()

    page.context.route("https://raw.githubusercontent.com/**", serve)
    page.goto(url + "?view=composer")
    expect(page.locator("html")).to_have_attribute("lang", "en")
    run = page.evaluate
    run("auto(false); openChat('first', 'Draft: old')")
    editor = page.locator("textarea")
    start = page.get_by_role("button", name="Dictate", exact=True)
    stop = page.get_by_role("button", name="Stop", exact=True)
    download = page.get_by_role("button", name="Download", exact=True)
    expect(editor).to_have_value("Draft: old")
    page.get_by_role("combobox", name="Spoken language").select_option(args.language)
    expect(page.locator(".c-lang-badge-btn")).to_contain_text("EN")
    editor.click()
    run("""async sample => {
        window.audio = new AudioContext();
        await audio.resume();
        window.clip = await audio.decodeAudioData(Uint8Array.from(atob(sample), c => c.charCodeAt(0)).buffer);
    }""", base64.b64encode(args.sample.read_bytes()).decode())
    start.click()
    expect(download).to_be_visible()
    assert not requests and run("calls") == 0
    download.click()
    expect(page.locator(".c-voice-ready")).to_be_visible(timeout=130000)
    assert len(requests) == 3 and run("calls") == 0
    editor.evaluate("e => {e.focus(); e.setSelectionRange(7, 10)}")
    start.click()
    expect(stop).to_be_visible()
    editor.press("Control+Enter")
    expect(page.locator(".c-btn-plain").get_by_text("Insert", exact=True)).to_be_disabled()
    expect(page.locator("body")).to_have_attribute("data-mic", "ended", timeout=30000)
    if args.shot:
        page.locator(".c-stage").screenshot(path=args.shot)
    stop.click()
    expect(editor).to_have_value(re.compile(r"^Draft: (?!old).+"))
    result = editor.input_value()
    print("Recognition:", result)
    assert args.contains.lower() in result.lower()
    assert run("pending.submit.length === 0 && tracks.every(t => t.readyState === 'ended')")

    run("mode = 'denied'")
    start.click()
    expect(page.locator(".c-inline-err")).to_contain_text("Microphone")
    run("mode = 'silent'")
    start.click()
    expect(stop).to_be_visible()
    stop.click()
    expect(page.locator(".c-inline-err")).to_contain_text("No speech")
    expect(editor).to_have_value(result)
    start.click()
    expect(stop).to_be_visible()
    editor.press("Escape")
    expect(editor).to_have_value(result)
    assert run("pending.cancel.length === 0 && tracks.every(t => t.readyState === 'ended')")
    run("mode = 'late'")
    start.click()
    expect(page.locator("body")).to_have_attribute("data-mic", "waiting")
    run("openChat('next', 'New draft')")
    expect(editor).to_have_value("New draft")
    run("grant()")
    assert run("tracks.every(t => t.readyState === 'ended')")
    expect(editor).to_have_value("New draft")
    assert len(requests) == 3, requests
    # A corrupted cached executable must be rejected before another mic request.
    run("""async () => {
        const cache = await caches.open('o-o-tinyasr-v10');
        const wasm = (await cache.keys()).find(r => r.url.endsWith('.wasm'));
        const corrupted = await (await cache.match(wasm)).arrayBuffer();
        new Uint8Array(corrupted)[0] ^= 1;
        await cache.put(wasm, new Response(corrupted));
    }""")
    previous = run("calls")
    start.click()
    expect(download).to_be_visible()
    assert run("calls") == previous and len(requests) == 3
    page.keyboard.press("Escape")
    expect(editor).to_have_value("New draft")
    assert not errors, errors
    print("Voice smoke checks passed")

    if args.all_languages:
        worker = next((Path(__file__).resolve().parents[1] / 'dist/assets').glob('tinyasr.worker-*.js'))
        languages = page.locator(".c-voice option").evaluate_all("opts => opts.map(o => o.value)")
        for language in languages:
            result = run("""async ([file, language]) => {
              const session = download => new Promise((resolve, reject) => {
                const worker = new Worker(file, {type:'module'});
                const timeout = setTimeout(() => { worker.terminate(); reject('timeout'); }, 30000);
                worker.onerror = reject;
                worker.onmessage = ({data}) => {
                  if (data.type === 'ready') {
                    worker.postMessage({type:'audio', pcm: new Float32Array(16000)});
                    worker.postMessage({type:'finish'});
                  } else if (data.type !== 'partial') {
                    clearTimeout(timeout);
                    worker.terminate();
                    resolve(data);
                  }
                };
                worker.postMessage({type:'prepare', language, download});
              });
              if ((await session(true)).type !== 'installed') throw Error(language);
              return session(false);
            }""", ["./assets/" + worker.name, language])
            assert result == {"type": "result", "text": ""}, (language, result)
        print("Verified language sessions:", ", ".join(languages))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("sample", type=Path)
    parser.add_argument("--contains", default="")
    parser.add_argument("--language", default="en")
    parser.add_argument("--edge", action="store_true", help="Use installed Microsoft Edge")
    parser.add_argument("--assets", type=Path)
    parser.add_argument("--shot", type=Path)
    parser.add_argument("--all-languages", action="store_true", help="Exercise every model (about 310 MB total)")
    args = parser.parse_args()
    dist = Path(__file__).resolve().parents[1] / "dist"
    with ThreadingHTTPServer(("127.0.0.1", 0), partial(Handler, directory=str(dist))) as server:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            with sync_playwright() as pw:
                browser = pw.chromium.launch(channel="msedge" if args.edge else None,
                                             args=["--autoplay-policy=no-user-gesture-required"])
                exercise(browser.new_page(), f"http://127.0.0.1:{server.server_port}/", args)
                browser.close()
        finally:
            server.shutdown()
