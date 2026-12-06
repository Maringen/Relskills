/**
 * Record a web page to MP4 with headless Chrome.
 *
 * Launches Chrome/Chromium, drives a page through the DevTools Protocol,
 * captures it with Page.startScreencast and encodes the frames with ffmpeg,
 * keeping each frame's real timestamp (the screencast is variable-rate).
 *
 * The page needs a way to say "I'm done": set `window.__filmDone = true`, or
 * `window.__filmError = "..."` to fail the recording.
 */

import { spawn } from 'node:child_process';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

const sleep = ms => new Promise(r => setTimeout(r, ms));

/* ------------------------------------------------------------------ CDP */
class CDP {
  constructor(ws) {
    this.ws = ws;
    this.seq = 0;
    this.pending = new Map();
    this.listeners = new Map();
    ws.addEventListener('message', ev => {
      const msg = JSON.parse(ev.data);
      if (msg.id !== undefined) {
        const p = this.pending.get(msg.id);
        if (!p) return;
        this.pending.delete(msg.id);
        msg.error ? p.reject(new Error(`${msg.error.message} (${p.method})`)) : p.resolve(msg.result);
        return;
      }
      const key = `${msg.sessionId || ''}:${msg.method}`;
      (this.listeners.get(key) || []).forEach(fn => fn(msg.params));
    });
  }

  static async connect(url) {
    const ws = new WebSocket(url);
    await new Promise((res, rej) => {
      ws.addEventListener('open', res, {once: true});
      ws.addEventListener('error', () => rej(new Error(`cannot connect to ${url}`)), {once: true});
    });
    return new CDP(ws);
  }

  send(method, params = {}, sessionId) {
    const id = ++this.seq;
    const payload = {id, method, params};
    if (sessionId) payload.sessionId = sessionId;
    this.ws.send(JSON.stringify(payload));
    return new Promise((resolve, reject) => this.pending.set(id, {resolve, reject, method}));
  }

  on(method, fn, sessionId) {
    const key = `${sessionId || ''}:${method}`;
    if (!this.listeners.has(key)) this.listeners.set(key, []);
    this.listeners.get(key).push(fn);
  }

  close() { this.ws.close(); }
}

async function waitForJson(url, timeoutMs = 15000) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    try {
      const r = await fetch(url);
      if (r.ok) return await r.json();
    } catch { /* not up yet */ }
    await sleep(150);
  }
  throw new Error(`devtools endpoint did not come up: ${url}`);
}

/* --------------------------------------------------------------- record */
/**
 * @param {object} opts
 * @param {number} opts.width      viewport width in CSS px
 * @param {number} opts.height     viewport height in CSS px
 * @param {string} opts.url        page to record
 * @param {string} opts.film       JS to evaluate once the page is ready
 * @param {string} opts.out        output .mp4
 * @param {number} [opts.fps]      output frame rate (default 30)
 * @param {number} [opts.quality]  screencast JPEG quality (default 82)
 * @param {number} [opts.crf]      x264 quality (default 17)
 * @param {number} [opts.maxMs]    give up after this long (default 4 min)
 */
export async function record({
  width, height, url, film, out,
  fps = 30, quality = 82, crf = 17, maxMs = 240000
}) {
  const chrome = process.env.CHROME_BIN || '/opt/brave.com/brave/brave';
  const work = path.join(os.tmpdir(), `relskills-film-${process.pid}-${Date.now()}`);
  const framesDir = path.join(work, 'frames');
  await fs.mkdir(framesDir, {recursive: true});
  await fs.mkdir(path.dirname(path.resolve(out)), {recursive: true});

  const port = 9400 + Math.floor(Math.random() * 400);
  const child = spawn(chrome, [
    '--headless=new',
    `--remote-debugging-port=${port}`,
    `--user-data-dir=${path.join(work, 'profile')}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-extensions',
    '--disable-features=Translate,MediaRouter',
    '--force-device-scale-factor=1',
    '--force-color-profile=srgb',
    '--hide-scrollbars',
    `--window-size=${width},${height}`,
    'about:blank'
  ], {stdio: ['ignore', 'ignore', 'pipe']});

  let stderr = '';
  child.stderr.on('data', d => { stderr += d.toString(); });

  const cleanup = async () => {
    child.kill('SIGKILL');
    await fs.rm(work, {recursive: true, force: true}).catch(() => {});
  };

  try {
    const info = await waitForJson(`http://127.0.0.1:${port}/json/version`);
    const cdp = await CDP.connect(info.webSocketDebuggerUrl);

    const {targetId} = await cdp.send('Target.createTarget', {url: 'about:blank'});
    const {sessionId} = await cdp.send('Target.attachToTarget', {targetId, flatten: true});

    await cdp.send('Page.enable', {}, sessionId);
    await cdp.send('Runtime.enable', {}, sessionId);
    await cdp.send('Emulation.setDeviceMetricsOverride',
      {width, height, deviceScaleFactor: 1, mobile: false}, sessionId);

    const loaded = new Promise(res => cdp.on('Page.loadEventFired', res, sessionId));
    await cdp.send('Page.navigate', {url}, sessionId);
    await loaded;

    // wait until the page has exposed its demo API
    for (let i = 0; i < 120; i++) {
      const r = await cdp.send('Runtime.evaluate',
        {expression: 'typeof setStep === "function" && typeof paint === "function"',
          returnByValue: true}, sessionId);
      if (r.result.value) break;
      await sleep(100);
    }

    const frames = [];
    const writes = new Set();

    cdp.on('Page.screencastFrame', ({data, metadata, sessionId: frameSession}) => {
      // ack first so Chrome keeps the frames coming, then persist off the hot path
      cdp.send('Page.screencastFrameAck', {sessionId: frameSession}, sessionId).catch(() => {});
      const file = path.join(framesDir, `f${String(frames.length + 1).padStart(6, '0')}.jpg`);
      frames.push({file, t: metadata.timestamp});
      const w = fs.writeFile(file, Buffer.from(data, 'base64')).catch(() => {});
      writes.add(w);
      w.finally(() => writes.delete(w));
    }, sessionId);

    await cdp.send('Page.startScreencast',
      {format: 'jpeg', quality, maxWidth: width, maxHeight: height, everyNthFrame: 1}, sessionId);

    const t0 = Date.now();
    await cdp.send('Runtime.evaluate', {expression: film, awaitPromise: false}, sessionId);

    // The film dresses the page, then waits for us, so its clock can start
    // once the screencast is live: the video then opens on the dressed page.
    for (let i = 0; i < 300; i++) {
      const r = await cdp.send('Runtime.evaluate',
        {expression: 'window.__filmReady === true', returnByValue: true}, sessionId);
      if (r.result.value) break;
      await sleep(50);
    }
    await sleep(300);
    const go = await cdp.send('Runtime.evaluate', {
      expression: '(window.__filmGo = true, performance.timeOrigin / 1000 + performance.now() / 1000)',
      returnByValue: true
    }, sessionId);
    let goAt = go.result.value;

    // the film reports the frame it opened on; anything earlier is dropped
    for (let i = 0; i < 40; i++) {
      const r = await cdp.send('Runtime.evaluate',
        {expression: 'window.__filmStarted || 0', returnByValue: true}, sessionId);
      if (r.result.value) { goAt = r.result.value; break; }
      await sleep(50);
    }

    let done = false;
    while (Date.now() - t0 < maxMs) {
      await sleep(500);
      const r = await cdp.send('Runtime.evaluate', {
        expression: 'JSON.stringify({d: !!window.__filmDone, e: window.__filmError || null})',
        returnByValue: true
      }, sessionId);
      const s = JSON.parse(r.result.value || '{}');
      if (s.e) throw new Error(`film failed: ${s.e}`);
      const secs = ((Date.now() - t0) / 1000).toFixed(1);
      process.stdout.write(`\r  recording… ${secs}s  ${frames.length} frames`);
      if (s.d) { done = true; break; }
    }
    if (!done) throw new Error(`film did not finish within ${maxMs / 1000}s`);

    await sleep(600);
    await cdp.send('Page.stopScreencast', {}, sessionId);
    await Promise.all(writes);
    await sleep(200);

    // Drop the pre-roll. Screencast frames can carry a timestamp a frame or
    // two newer than their pixels, so skip a little past the film's start —
    // every film holds its opening shot still for that long.
    const start = frames.findIndex(f => f.t >= goAt + 0.35);
    if (start > 0) frames.splice(0, start);

    const seconds = (frames[frames.length - 1].t - frames[0].t);
    console.log(`\r  captured ${frames.length} frames over ${seconds.toFixed(1)}s`);

    await cdp.send('Browser.close').catch(() => {});
    cdp.close();

    if (frames.length < 5) throw new Error(`not enough frames captured (${frames.length})`);

    /* --- assemble: one concat entry per frame, with its real duration -- */
    const listPath = path.join(work, 'list.txt');
    const lines = [];
    for (let i = 0; i < frames.length; i++) {
      const dur = Math.max(1 / 240, (frames[i + 1]?.t ?? frames[i].t + 0.5) - frames[i].t);
      lines.push(`file '${frames[i].file}'`, `duration ${dur.toFixed(4)}`);
    }
    lines.push(`file '${frames[frames.length - 1].file}'`, 'duration 1.0');
    await fs.writeFile(listPath, lines.join('\n') + '\n');

    await new Promise((res, rej) => {
      const ff = spawn('ffmpeg', [
        '-y', '-hide_banner', '-loglevel', 'error',
        '-f', 'concat', '-safe', '0', '-i', listPath,
        '-vf', `fps=${fps},scale=in_range=full:out_range=tv,format=yuv420p`,
        '-pix_fmt', 'yuv420p', '-color_range', 'tv',
        '-c:v', 'libx264', '-preset', 'slow', '-crf', String(crf),
        '-profile:v', 'high', '-level', '4.2',
        '-r', String(fps), '-movflags', '+faststart',
        out
      ], {stdio: ['ignore', 'inherit', 'inherit']});
      ff.on('exit', code => code === 0
        ? res()
        : rej(new Error(`ffmpeg exited ${code}`)));
    });

    const stat = await fs.stat(out);
    return {frames: frames.length, seconds, bytes: stat.size, out: path.resolve(out)};
  } catch (err) {
    if (stderr.trim()) {
      const tail = stderr.trim().split('\n').slice(-6).join('\n');
      err.message += `\n${tail}`;
    }
    throw err;
  } finally {
    await cleanup();
  }
}
