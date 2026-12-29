// The AudioContext resamples the microphone to 16 kHz and the node mixes
// down to mono. Batch render quanta so the UI handles only ~10 events/s.
class VoicePcm extends AudioWorkletProcessor {
  constructor() {
    super();
    this.buffer = new Float32Array(1600);
    this.used = 0;
    this.done = false;
    this.port.onmessage = () => {
      if (this.used) this.port.postMessage(this.buffer.slice(0, this.used));
      this.done = true;
      this.port.postMessage(null);
    };
  }

  process(inputs) {
    if (this.done) return false;
    const channel = inputs[0][0];
    if (channel) {
      for (const sample of channel) {
        this.buffer[this.used++] = sample;
        if (this.used === this.buffer.length) {
          this.port.postMessage(this.buffer);
          this.used = 0;
        }
      }
    }
    return true; // Leave the output silent.
  }
}

registerProcessor('voice-pcm', VoicePcm);
