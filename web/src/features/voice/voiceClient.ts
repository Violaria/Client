/** A voice connection of a Session: microphone audio to the Host, its frames and reply audio back. */
import {
  CurrentProtocolVersion,
  ProtocolLimits,
  VoiceTransport,
  type ErrorInfo,
  type VoiceHostFrame,
  type VoiceSettings,
} from '@armillary/protocol';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

/** Microphone samples are cut into frames of this length before they are sent. */
const FRAME_MS = 40;
/** How often playback progress is reported while a reply plays. */
const REPORT_MS = 250;

/** Downsamples the microphone to 16 kHz signed 16-bit mono and posts it in frames. */
const capture = `
class Capture extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.rate = options.processorOptions.rate;
    this.frame = options.processorOptions.frame;
    this.step = sampleRate / this.rate;
    this.position = 0;
    this.pending = new Int16Array(this.frame);
    this.filled = 0;
  }
  process(inputs) {
    const input = inputs[0] && inputs[0][0];
    if (!input) return true;
    while (this.position < input.length) {
      const at = Math.floor(this.position);
      const next = Math.min(at + 1, input.length - 1);
      const fraction = this.position - at;
      const sample = input[at] * (1 - fraction) + input[next] * fraction;
      this.pending[this.filled++] = Math.max(-32768, Math.min(32767, Math.round(sample * 32767)));
      if (this.filled === this.frame) {
        this.port.postMessage(this.pending.buffer, [this.pending.buffer]);
        this.pending = new Int16Array(this.frame);
        this.filled = 0;
      }
      this.position += this.step;
    }
    this.position -= input.length;
    return true;
  }
}
registerProcessor('armillary-capture', Capture);
`;

/** The reply audio of one turn: what was scheduled and from when. */
interface Playing {
  turn: number;
  sources: AudioBufferSourceNode[];
  /** Audio-clock times at which each piece starts and ends. */
  spans: Array<[number, number]>;
}

export interface VoiceEvents {
  frame: (frame: VoiceHostFrame) => void;
  /** Whether reply audio is playing now. */
  playing: (playing: boolean) => void;
  closed: (failure?: Failure) => void;
}

export class VoiceConnection {
  private socket: WebSocket;
  private microphone?: MediaStream;
  private input?: AudioContext;
  private output = new AudioContext();
  private queueEnd = 0;
  private turns = new Map<number, Playing>();
  private timer?: ReturnType<typeof setInterval>;
  private ended = false;
  private events: VoiceEvents;

  constructor(session: string, settings: VoiceSettings, events: VoiceEvents) {
    validate('VoiceSettings', settings);
    this.events = events;
    const scheme = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const path = route('OpenVoice', { SessionId: session }).path;
    this.socket = new WebSocket(`${scheme}//${location.host}${path}`, [
      VoiceTransport.WebSocketProtocol,
      `${VoiceTransport.VersionOffer}${CurrentProtocolVersion}`,
    ]);
    this.socket.binaryType = 'arraybuffer';
    this.socket.onopen = () => this.socket.send(JSON.stringify({ Type: 'Start', Start: settings }));
    this.socket.onmessage = (message) => this.receive(message.data as ArrayBuffer | string);
    this.socket.onclose = () => this.end();
    this.socket.onerror = () => this.end(new Failure('Voice.Connection', 'Voice connection failed'));
  }

  private receive(data: ArrayBuffer | string) {
    if (typeof data !== 'string') {
      this.play(data);
      return;
    }
    let frame: VoiceHostFrame;
    try {
      frame = JSON.parse(data) as VoiceHostFrame;
      validate('VoiceHostFrame', frame);
    } catch {
      this.end(new Failure('Protocol.Invalid', 'Invalid voice frame'));
      return;
    }
    if (frame.Type === 'Ready') void this.listen(frame.SampleRate ?? ProtocolLimits.VoiceInputSampleRate);
    if (frame.Type === 'Interrupted' && frame.Turn !== undefined) this.silence(frame.Turn);
    if (frame.Type === 'Failed' && frame.Error) {
      const error: ErrorInfo = frame.Error;
      this.end(new Failure(error.Code, error.Message, false, error.Class, error.Params));
      return;
    }
    this.events.frame(frame);
  }

  private async listen(rate: number) {
    try {
      this.microphone = await navigator.mediaDevices.getUserMedia({
        audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true },
      });
      if (this.ended) return this.release();
      this.input = new AudioContext();
      const module = URL.createObjectURL(new Blob([capture], { type: 'text/javascript' }));
      await this.input.audioWorklet.addModule(module);
      URL.revokeObjectURL(module);
      const node = new AudioWorkletNode(this.input, 'armillary-capture', {
        processorOptions: { rate, frame: (rate * FRAME_MS) / 1000 },
      });
      node.port.onmessage = (message: MessageEvent<ArrayBuffer>) => {
        if (this.socket.readyState === WebSocket.OPEN) this.socket.send(message.data);
      };
      this.input.createMediaStreamSource(this.microphone).connect(node);
      this.timer = setInterval(() => this.report(), REPORT_MS);
    } catch {
      this.end(new Failure('Voice.Microphone', 'The microphone is unavailable'));
    }
  }

  /** Schedules one piece of reply audio: u32 turn, u32 sample rate, then s16le mono samples. */
  private play(data: ArrayBuffer) {
    if (data.byteLength < 10) return;
    const view = new DataView(data);
    const turn = view.getUint32(0, true);
    const rate = view.getUint32(4, true);
    const samples = new Int16Array(data.slice(8, 8 + Math.floor((data.byteLength - 8) / 2) * 2));
    const buffer = this.output.createBuffer(1, samples.length, rate);
    const channel = buffer.getChannelData(0);
    for (let index = 0; index < samples.length; index++) channel[index] = samples[index]! / 32768;
    const source = this.output.createBufferSource();
    source.buffer = buffer;
    source.connect(this.output.destination);
    const start = Math.max(this.output.currentTime + 0.05, this.queueEnd);
    source.start(start);
    this.queueEnd = start + buffer.duration;
    const playing = this.turns.get(turn) ?? { turn, sources: [], spans: [] };
    playing.sources.push(source);
    playing.spans.push([start, this.queueEnd]);
    this.turns.set(turn, playing);
    this.events.playing(true);
  }

  /** Milliseconds of a turn's reply heard so far. */
  private heard(playing: Playing): number {
    const now = this.output.currentTime;
    const seconds = playing.spans.reduce((sum, [start, end]) => sum + Math.max(0, Math.min(now, end) - start), 0);
    return Math.round(seconds * 1000);
  }

  private send(turn: number, milliseconds: number) {
    if (this.socket.readyState !== WebSocket.OPEN) return;
    this.socket.send(JSON.stringify({ Type: 'Played', Played: { Turn: turn, Milliseconds: milliseconds } }));
  }

  /** Reports progress of every turn still playing; a turn that finished is reported once more and forgotten. */
  private report() {
    const now = this.output.currentTime;
    for (const playing of this.turns.values()) {
      this.send(playing.turn, this.heard(playing));
      if ((playing.spans.at(-1)?.[1] ?? 0) <= now) this.turns.delete(playing.turn);
    }
    if (this.turns.size === 0) this.events.playing(false);
  }

  /** Stops the reply of `turn` and every earlier one. */
  private silence(turn: number) {
    for (const playing of [...this.turns.values()]) {
      if (playing.turn > turn) continue;
      this.send(playing.turn, this.heard(playing));
      for (const source of playing.sources) source.stop();
      this.turns.delete(playing.turn);
    }
    this.queueEnd = Math.max(this.output.currentTime, ...[...this.turns.values()].map((p) => p.spans[0]?.[0] ?? 0));
    if (this.turns.size === 0) this.events.playing(false);
  }

  private release() {
    for (const track of this.microphone?.getTracks() ?? []) track.stop();
    void this.input?.close();
    clearInterval(this.timer);
  }

  private end(failure?: Failure) {
    if (this.ended) return;
    this.ended = true;
    this.release();
    for (const playing of this.turns.values()) for (const source of playing.sources) source.stop();
    void this.output.close();
    if (this.socket.readyState === WebSocket.OPEN || this.socket.readyState === WebSocket.CONNECTING)
      this.socket.close();
    this.events.playing(false);
    this.events.closed(failure);
  }

  /** Ends the connection: the Host finishes the current turn and records it. */
  stop() {
    if (this.socket.readyState === WebSocket.OPEN) this.socket.send(JSON.stringify({ Type: 'Stop' }));
    this.release();
    setTimeout(() => this.end(), 1500);
  }
}
