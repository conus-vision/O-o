import type { SoundId } from '@shared/types';

let audioCtx: AudioContext | null = null;

function getAudioContext(): AudioContext | null {
  if (typeof window === 'undefined') return null;
  const Ctx = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctx) return null;
  if (!audioCtx) {
    audioCtx = new Ctx();
  }
  return audioCtx;
}

function tone(
  ctx: AudioContext,
  startAt: number,
  duration: number,
  freqStart: number,
  freqEnd: number,
  gainPeak: number,
  type: OscillatorType = 'sine'
) {
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  osc.type = type;
  osc.frequency.setValueAtTime(freqStart, startAt);
  if (freqEnd !== freqStart) {
    osc.frequency.exponentialRampToValueAtTime(Math.max(20, freqEnd), startAt + duration);
  }
  gain.gain.setValueAtTime(0.0001, startAt);
  gain.gain.linearRampToValueAtTime(gainPeak, startAt + 0.012);
  gain.gain.exponentialRampToValueAtTime(0.0001, startAt + duration);

  osc.connect(gain);
  gain.connect(ctx.destination);
  osc.start(startAt);
  osc.stop(startAt + duration + 0.02);
}

/**
 * Pure Web Audio synthesizer for crisp O!o! notification sounds (zero external assets).
 */
export function playAlertSound(soundId: SoundId, volume = 0.75): void {
  if (soundId === 'none' || volume <= 0.01) return;
  const ctx = getAudioContext();
  if (!ctx) return;

  const schedule = () => {
    const v = Math.max(0.05, Math.min(1, volume)) * 0.36;
    const t = ctx.currentTime + 0.01;

    switch (soundId) {
      case 'knock': {
        // Signature "Тук-тук" — two warm woody knocks
        for (const offset of [0, 0.145]) {
          tone(ctx, t + offset, 0.09, 230, 95, v * 1.15, 'triangle');
          tone(ctx, t + offset, 0.05, 520, 260, v * 0.45, 'sine');
        }
        break;
      }
      case 'chime': {
        tone(ctx, t, 0.26, 784, 784, v * 0.85, 'sine');
        tone(ctx, t + 0.11, 0.34, 1046.5, 1046.5, v * 0.9, 'sine');
        break;
      }
      case 'drop': {
        tone(ctx, t, 0.19, 440, 920, v * 0.9, 'sine');
        tone(ctx, t + 0.14, 0.12, 880, 1180, v * 0.4, 'sine');
        break;
      }
      case 'double': {
        tone(ctx, t, 0.12, 880, 880, v * 0.85, 'triangle');
        tone(ctx, t + 0.14, 0.18, 1174.6, 1174.6, v * 0.95, 'triangle');
        break;
      }
      case 'urgent': {
        // Distinct, pleasant-yet-urgent VIP triad
        tone(ctx, t, 0.13, 659.25, 659.25, v * 0.95, 'triangle');
        tone(ctx, t + 0.11, 0.13, 880, 880, v * 1.0, 'triangle');
        tone(ctx, t + 0.22, 0.24, 1318.5, 1318.5, v * 1.1, 'sine');
        tone(ctx, t + 0.42, 0.22, 1318.5, 1046.5, v * 0.85, 'sine');
        break;
      }
    }
  };

  if (ctx.state === 'suspended') {
    void ctx.resume().then(schedule).catch(() => {});
  } else {
    schedule();
  }
}
