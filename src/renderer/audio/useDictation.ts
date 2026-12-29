import { useCallback, useEffect, useRef, useState } from 'react';
import type { SpeechRequest, SpeechResponse } from './dictation';

type Phase = 'idle' | 'preparing' | 'confirm' | 'downloading' | 'permission' | 'recording' | 'finishing';
type Notice = 'voiceError' | 'voiceMicError' | 'voiceEmpty' | 'voiceInstalled';
type Capture = {
  worker: Worker;
  stream?: MediaStream;
  context?: AudioContext;
  node?: AudioWorkletNode;
  timer?: number;
  deadline?: number;
};

function releaseMic(job: Capture) {
  job.stream?.getTracks().forEach(track => track.stop());
  job.node?.port.close();
  job.node?.disconnect();
  if (job.context && job.context.state !== 'closed') void job.context.close();
  window.clearInterval(job.timer);
}

export function useDictation() {
  const active = useRef<Capture | null>(null);
  const [phase, setPhase] = useState<Phase>('idle');
  const [notice, setNotice] = useState<Notice | null>(null);
  const [seconds, setSeconds] = useState(0);
  const [preview, setPreview] = useState('');
  const [mb, setMb] = useState(0);

  const cancel = useCallback((message: Notice | null = null) => {
    const job = active.current;
    active.current = null;
    if (job) {
      window.clearTimeout(job.deadline);
      releaseMic(job);
      job.worker.terminate();
    }
    setPhase('idle');
    setPreview('');
    setNotice(message);
  }, []);

  const stop = useCallback(() => {
    const job = active.current;
    if (!job?.node || job.deadline !== undefined) return;
    setPhase('finishing');
    window.clearInterval(job.timer);
    job.stream?.getTracks().forEach(track => track.stop());
    job.node.port.postMessage('flush');
    job.deadline = window.setTimeout(() => {
      if (active.current === job) cancel('voiceError');
    }, 15_000);
  }, [cancel]);

  useEffect(() => {
    const hide = () => { if (document.hidden) cancel(); };
    const blur = () => { if (active.current?.stream) cancel(); };
    document.addEventListener('visibilitychange', hide);
    window.addEventListener('blur', blur);
    window.addEventListener('pagehide', blur);
    return () => {
      document.removeEventListener('visibilitychange', hide);
      window.removeEventListener('blur', blur);
      window.removeEventListener('pagehide', blur);
      cancel();
    };
  }, [cancel]);

  const start = (language: string, download: boolean, onText: (text: string) => void) => {
    cancel();
    let worker: Worker;
    try {
      worker = new Worker(new URL('./tinyasr.worker.ts', import.meta.url), { type: 'module' });
    } catch {
      cancel('voiceError');
      return;
    }
    const job: Capture = { worker };
    active.current = job;
    setPhase(download ? 'downloading' : 'preparing');
    const current = () => active.current === job;
    const fail = (key: Notice) => { if (current()) cancel(key); };
    const post = (request: SpeechRequest) => worker.postMessage(request);
    job.deadline = window.setTimeout(() => fail('voiceError'), download ? 135_000 : 30_000);

    const record = async () => {
      setPhase('permission');
      window.clearTimeout(job.deadline);
      job.deadline = window.setTimeout(() => fail('voiceMicError'), 45_000);
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      if (!current() || document.hidden || !document.hasFocus()) {
        stream.getTracks().forEach(track => track.stop());
        return fail('voiceMicError');
      }
      job.stream = stream;
      stream.getAudioTracks()[0].onended = () => fail('voiceMicError');
      const ctx = job.context = new AudioContext({ sampleRate: 16000 });
      await ctx.audioWorklet.addModule('./voice-pcm.js');
      if (!current()) return;
      await ctx.resume();
      if (!current()) return;
      const node = job.node = new AudioWorkletNode(ctx, 'voice-pcm', {
        channelCount: 1, channelCountMode: 'explicit',
      });
      node.onprocessorerror = () => fail('voiceMicError');
      node.port.onmessage = ({ data }: MessageEvent<Float32Array | null>) => {
        if (!current()) return;
        if (data) post({ type: 'audio', pcm: data });
        else {
          releaseMic(job);
          post({ type: 'finish' });
        }
      };
      ctx.createMediaStreamSource(stream).connect(node).connect(ctx.destination);
      window.clearTimeout(job.deadline);
      job.deadline = undefined;
      const started = performance.now();
      setSeconds(0);
      setPhase('recording');
      job.timer = window.setInterval(() => {
        if (!current()) return;
        const elapsed = Math.floor((performance.now() - started) / 1000);
        setSeconds(elapsed);
        if (elapsed >= 90) stop();
      }, 250);
    };

    worker.onerror = worker.onmessageerror = () => fail('voiceError');
    worker.onmessage = ({ data }: MessageEvent<SpeechResponse>) => {
      if (!current()) return;
      switch (data.type) {
        case 'download':
          cancel();
          setMb(data.mb);
          setPhase('confirm');
          break;
        case 'installed': cancel('voiceInstalled'); break;
        case 'ready': void record().catch(() => fail('voiceMicError')); break;
        case 'partial': setPreview(data.text); break;
        case 'result':
          cancel(data.text ? null : 'voiceEmpty');
          if (data.text) onText(data.text);
          break;
        case 'error': cancel('voiceError'); break;
      }
    };
    post({ type: 'prepare', language, download });
  };

  return { phase, busy: phase !== 'idle', start, stop, cancel, preview, notice, seconds, mb };
}
