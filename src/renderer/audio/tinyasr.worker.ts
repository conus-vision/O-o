import { packs, type SpeechRequest, type SpeechResponse } from './dictation';

// Pinned single-threaded build, API v10. The worker and its WASM memory
// belong to one recording. The only persisted data is verified public files.
const revision = '8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0';
const base = `https://raw.githubusercontent.com/dkaraush/tinyasr/${revision}/`;
const assets: Record<string, [number, string]> = {
  'web/tinyasr.wasm': [885977, 'feaf674f85b66ff80243397f3c10f103d5eef92ffae277490601ea45af2eb0e7'],
  'models/silero_vad.onnx.gz': [1936861, '4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13'],
  'models/en-ru-uk.tzf.gz': [33400935, '5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53'],
  'models/fr-de.tzf.gz': [32274593, 'bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226'],
  'models/en-es-it-pt.tzf.gz': [32201841, '7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20'],
  'models/pl-cs-sk.tzf.gz': [31813790, '571550b959e5214de3d8426db75cf108eda63bb532795200c32f0838fbb91849'],
  'models/tr-az.tzf.gz': [31313514, '84120b4649fa4d0d44888ef149d03cac9e4cdfd895d3dd17739f07cc63c85f67'],
  'models/nl-sv-no-da-is-af.tzf.gz': [38278216, 'f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234'],
  'models/zh.tzf.gz': [37248441, '5c381dab6ed388ac485c957835e3fe0d67edaebf00c98163b0666dabab478eea'],
  'models/ja.tzf.gz': [38764152, 'a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7'],
  'models/ko.tzf.gz': [37771646, '90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0'],
};

function send(message: SpeechResponse) {
  self.postMessage(message);
}

async function verified(path: string, response: Response) {
  const [size, expected] = assets[path];
  const data = await response.arrayBuffer();
  if (!response.ok || data.byteLength !== size) return null;
  const hash = await crypto.subtle.digest('SHA-256', data);
  const hex = Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, '0')).join('');
  return hex === expected ? data : null;
}

async function load(cache: Cache, path: string, download: boolean) {
  const url = base + path;
  const cached = await cache.match(url);
  if (cached) {
    const bytes = await verified(path, cached);
    if (bytes) return bytes;
    await cache.delete(url);
  }
  if (!download) return null;
  const response = await fetch(url, {
    credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer',
    cache: 'no-store', signal: AbortSignal.timeout(120_000),
  });
  const bytes = await verified(path, response);
  if (!bytes) throw Error('Invalid speech asset');
  await cache.put(url, new Response(bytes));
  return bytes;
}

async function inflate(data: ArrayBuffer) {
  return new Response(new Blob([data]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
}

type Asr = {
  memory: WebAssembly.Memory;
  tinyasr_version(): number;
  tinyasr_alloc(size: number): number;
  tinyasr_dealloc(ptr: number, size: number): void;
  tinyasr_load(model: number, length: number, vad: number, vadLength: number, error: number, capacity: number): number;
  tinyasr_clock(): number;
  tinyasr_session_new(model: number, language: number, clock: number, beam: number, lowCpu: number, error: number, capacity: number): number;
  tinyasr_session_push(session: number, audio: number, samples: number): number;
  tinyasr_session_finish(session: number): number;
};

let asr: Asr;
let session = 0;
let committed = '';

function withBytes(bytes: Uint8Array, run: (ptr: number) => number): number {
  const ptr = asr.tinyasr_alloc(bytes.length);
  if (!ptr) throw Error('Allocation failed');
  new Uint8Array(asr.memory.buffer, ptr, bytes.length).set(bytes);
  try {
    return run(ptr);
  } finally {
    asr.tinyasr_dealloc(ptr, bytes.length);
  }
}

async function prepare(language: string, download: boolean) {
  if (!Object.hasOwn(packs, language)) throw Error('Unsupported language');
  const cache = await caches.open('o-o-tinyasr-v10');
  const files = ['web/tinyasr.wasm', 'models/silero_vad.onnx.gz', `models/${packs[language]}.tzf.gz`];
  const [wasm, vad, model] = await Promise.all(files.map(path => load(cache, path, download)));
  if (!wasm || !vad || !model) {
    const missing = [wasm, vad, model].reduce((n, bytes, i) => n + (bytes ? 0 : assets[files[i]][0]), 0);
    send({ type: 'download', mb: Math.ceil(missing / 1_000_000) });
    return;
  }
  // A download can take minutes. Require another click before opening the mic.
  if (download) return send({ type: 'installed' });
  const { instance } = await WebAssembly.instantiate(wasm, { env: { now: () => performance.now() / 1000 } });
  asr = instance.exports as unknown as Asr;
  if (asr.tinyasr_version() !== 10) throw Error('Unsupported API');
  const detector = new Uint8Array(await inflate(vad));
  const speech = new Uint8Array(await inflate(model));
  const handle = withBytes(speech, m => withBytes(detector, v =>
    asr.tinyasr_load(m, speech.length, v, detector.length, 0, 0)));
  if (!handle) throw Error('Invalid model');
  const code = new TextEncoder().encode((language === 'zh' ? 'zh-Hans' : language) + '\0');
  session = withBytes(code, l => asr.tinyasr_session_new(handle, l, asr.tinyasr_clock(), 4, 0, 0, 0));
  if (!session) throw Error('Session failed');
  send({ type: 'ready' });
}

type Word = { text: string; join?: boolean };
type SpeechEvent = { type: 'commit'; words: Word[] } | { type: 'partial'; open: Word[]; tail: Word[] } | { type: 'eou' };

function append(prefix: string, words: Word[]) {
  return words.reduce((text, word) => text + (text && !word.join ? ' ' : '') + word.text, prefix);
}

function processEvents(ptr: number, final: boolean) {
  if (!ptr) throw Error('Missing result');
  const memory = new Uint8Array(asr.memory.buffer);
  const end = memory.indexOf(0, ptr);
  if (end < 0) throw Error('Invalid result');
  const events: SpeechEvent[] = JSON.parse(new TextDecoder().decode(memory.subarray(ptr, end)));
  let preview = '';
  for (const event of events) {
    if (event.type === 'commit') {
      committed = append(committed, event.words);
      preview = committed;
    } else if (event.type === 'partial') {
      preview = append(append(committed, event.open), event.tail);
    }
  }
  if (final) send({ type: 'result', text: committed.trim() });
  else if (preview) send({ type: 'partial', text: preview });
}

self.onmessage = async ({ data }: MessageEvent<SpeechRequest>) => {
  try {
    if (data.type === 'prepare') {
      await prepare(data.language, data.download);
    } else if (data.type === 'audio') {
      const pcm = data.pcm;
      const ptr = withBytes(new Uint8Array(pcm.buffer, pcm.byteOffset, pcm.byteLength),
        p => asr.tinyasr_session_push(session, p, pcm.length));
      processEvents(ptr, false);
    } else {
      processEvents(asr.tinyasr_session_finish(session), true);
    }
  } catch {
    send({ type: 'error' });
  }
};
