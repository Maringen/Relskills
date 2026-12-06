#!/usr/bin/env node
/**
 * Record a walkthrough of the Relskills product demo.
 *
 *   node scripts/record-demo.mjs [out.mp4]
 *
 * Drives static/demos/demoday.html in headless Chrome over CDP and records the
 * page with Page.startScreencast, then assembles the frames with ffmpeg.
 *
 * Requires: a Chromium/Chrome binary (CHROME_BIN or Brave), ffmpeg on PATH, and
 * the app serving the demo (default http://127.0.0.1:5000/demos/demoday.html).
 */

import { spawn } from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';

const CHROME = process.env.CHROME_BIN || '/opt/brave.com/brave/brave';
const DEMO_URL = process.env.DEMO_URL || 'http://127.0.0.1:5000/demos/demoday.html';
const OUT = path.resolve(process.argv[2] || 'recordings/demo.mp4');
const W = 1080, H = 1080, FPS = 30;
const WORK = path.join(os.tmpdir(), 'relskills-video');
const FRAMES = path.join(WORK, 'frames');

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
      ws.addEventListener('open', res, { once: true });
      ws.addEventListener('error', () => rej(new Error(`cannot connect to ${url}`)), { once: true });
    });
    return new CDP(ws);
  }

  send(method, params = {}, sessionId) {
    const id = ++this.seq;
    const payload = { id, method, params };
    if (sessionId) payload.sessionId = sessionId;
    this.ws.send(JSON.stringify(payload));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject, method }));
  }

  on(method, fn, sessionId) {
    const key = `${sessionId || ''}:${method}`;
    if (!this.listeners.has(key)) this.listeners.set(key, []);
    this.listeners.get(key).push(fn);
  }

  close() { this.ws.close(); }
}

const sleep = ms => new Promise(r => setTimeout(r, ms));

async function waitForHttp(url, timeoutMs = 10000) {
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

/* ------------------------------------------------------- the walkthrough */
const FILM = String.raw`
(async () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const $ = s => document.querySelector(s);
  const card = $('.demo-card');
  const svg = document.getElementById('graph');

  /* --- film dressing ------------------------------------------------- */
  const st = document.createElement('style');
  st.textContent = [
    'html,body{overflow:hidden!important;height:100%!important;background:linear-gradient(160deg,#f7f8fc 0%,#eceff7 55%,#e6eaf4 100%)!important}',
    '.demo-shell{padding:0!important;height:100vh!important;overflow:hidden!important;background:transparent!important}',
    '.demo-card{transform:scale(1.625);transform-origin:center center;box-shadow:0 24px 70px rgba(30,41,59,.20),0 2px 8px rgba(30,41,59,.06)!important}',
    '#film-cursor{position:fixed;left:540px;top:540px;width:20px;height:22px;z-index:9999;pointer-events:none;opacity:0;',
    'transition:left .42s cubic-bezier(.22,.68,.24,1),top .42s cubic-bezier(.22,.68,.24,1),transform .1s ease,opacity .4s ease;',
    'transform:translate(-1px,-1px)}',
    '#film-cursor.press{transform:translate(-1px,-1px) scale(.82)}',
    '#film-ring{position:fixed;width:26px;height:26px;margin:-13px 0 0 -13px;border-radius:50%;border:2px solid rgba(102,126,234,.9);z-index:9998;pointer-events:none;opacity:0;transform:scale(.3)}',
    '#film-ring.go{animation:filmRing .5s ease-out}',
    '@keyframes filmRing{0%{opacity:.9;transform:scale(.3)}100%{opacity:0;transform:scale(2.2)}}'
  ].join('');

  document.head.appendChild(st);

  const cur = document.createElement('div');
  cur.id = 'film-cursor';
  cur.innerHTML = '<svg viewBox="0 0 20 22" width="20" height="22"><path d="M1 1 L1 17.2 L5.6 12.9 L8.6 19.6 L11.6 18.2 L8.6 11.7 L15 11.4 Z" fill="#fff" stroke="#111827" stroke-width="1.4" stroke-linejoin="round"/></svg>';
  document.body.appendChild(cur);
  const ring = document.createElement('div');
  ring.id = 'film-ring';
  document.body.appendChild(ring);

  const place = (x, y) => { cur.style.left = x + 'px'; cur.style.top = y + 'px'; };
  const moveToEl = async (el, dy = 0, ms = 420) => {
    const b = el.getBoundingClientRect();
    place(b.left + b.width / 2, b.top + b.height / 2 + dy);
    await sleep(ms);
  };
  const moveToNode = async (id, ms = 420) => {
    const p = POS.get(id);
    const q = svg.createSVGPoint();
    q.x = (p.x - S.view.cx) * S.view.z + S.view.x;
    q.y = (p.y - S.view.cy) * S.view.z + S.view.y;
    const sp = q.matrixTransform(svg.getScreenCTM());
    place(sp.x, sp.y);
    await sleep(ms);
  };
  const click = async () => {
    cur.classList.add('press');
    ring.style.left = cur.style.left; ring.style.top = cur.style.top;
    ring.classList.remove('go'); void ring.offsetWidth; ring.classList.add('go');
    await sleep(110);
    cur.classList.remove('press');
    await sleep(120);
  };
  const clickEl = async (el, dy = 0) => {
    await moveToEl(el, dy);
    await click();
    el.dispatchEvent(new MouseEvent('click', {bubbles: true}));
    await sleep(160);
  };
  const clickNode = async (id) => {
    await moveToNode(id);
    await click();
    pickNode(id);
    await sleep(160);
  };
  const typeInto = async (el, text, ms = 95) => {
    el.focus();
    el.value = '';
    el.dispatchEvent(new Event('input', {bubbles: true}));
    for (const ch of text) {
      el.value += ch;
      el.dispatchEvent(new Event('input', {bubbles: true}));
      await sleep(ms);
    }
  };
  const glide = (z0, z1, ms) => new Promise(res => {
    const t0 = performance.now();
    const tick = now => {
      const k = Math.min(1, (now - t0) / ms);
      const e = 1 - Math.pow(1 - k, 2);
      S.view = {x: W / 2, y: H / 2, z: z0 + (z1 - z0) * e, cx: W / 2, cy: H / 2};
      paintView();
      k < 1 ? requestAnimationFrame(tick) : res();
    };
    requestAnimationFrame(tick);
  });

  /* --- opening: the whole graph, then a slow push-in ------------------ */
  S.messages = []; renderChat();
  toggleChat(false);
  setStep(1);
  clearFilters();
  document.getElementById('q').value = '';
  S.q = ''; S.focus = null; S.zoom = 1;
  renderGraph(true);
  S.view = {x: W / 2, y: H / 2, z: 0.88, cx: W / 2, cy: H / 2};
  paint();
  place(540, 980);
  await sleep(900);
  cur.style.opacity = '1';
  await sleep(700);
  await glide(0.88, 1.02, 6000);
  await sleep(1400);

  /* --- 01 · browse by skill ------------------------------------------ */
  await clickEl($('#f-skill'), 0);
  await sleep(300);
  $('#f-skill').value = 'Python';
  $('#f-skill').dispatchEvent(new Event('change', {bubbles: true}));
  await sleep(900);
  await clickEl($('#filters .btn-primary'));
  await sleep(4200);
  await clickNode('skill_1');
  await sleep(3200);

  /* --- 02 · search the graph ----------------------------------------- */
  setStep(2);
  document.getElementById('q').value = '';
  S.q = ''; S.focus = null; S.zoom = 1;
  renderGraph(true);
  await sleep(900);
  const search = document.getElementById('q');
  await moveToEl(search, 0, 420);
  await click();
  await typeInto(search, 'python', 115);
  await sleep(3600);
  search.value = '';
  search.dispatchEvent(new Event('input', {bubbles: true}));
  await sleep(1200);
  await typeInto(search, 'kubernetes', 85);
  await sleep(3400);
  search.value = '';
  search.dispatchEvent(new Event('input', {bubbles: true}));
  await sleep(1400);

  /* --- 03 · ask in plain English ------------------------------------- */
  setStep(3);
  S.messages = []; renderChat();
  S.focus = null; renderGraph(true);
  await sleep(1200);
  const chatIn = document.getElementById('chatInput');
  await moveToEl(chatIn, 0, 420);
  await click();
  await typeInto(chatIn, 'Who knows Python?', 85);
  await sleep(600);
  await clickEl($('.chat-in button'));
  await sleep(4000);
  await moveToEl(chatIn, 0, 380);
  await click();
  await typeInto(chatIn, 'Who works in Engineering?', 55);
  await sleep(500);
  await clickEl($('.chat-in button'));
  await sleep(4200);
  await clickEl($('#m-cy'));
  await sleep(700);
  await typeInto(chatIn, 'MATCH (e:Employee)-[:PROFICIENT_IN]->(s:Skill {name: "Go"}) RETURN e.name', 26);
  await sleep(500);
  await clickEl($('.chat-in button'));
  await sleep(3800);
  await clickEl($('#langs button:nth-child(2)'));
  await sleep(4600);
  await clickEl($('#langs button:nth-child(4)'));
  await sleep(3600);

  /* --- outro ---------------------------------------------------------- */
  await clickEl($('.chat-hd'));
  await sleep(1200);
  await clickEl($('.controls button:nth-child(1)'));
  await sleep(1400);
  await clickEl($('.controls button:nth-child(2)'));
  await sleep(3000);
  setStep(1);
  setLang('en');
  clearFilters();
  document.getElementById('q').value = '';
  S.q = ''; S.focus = null; S.zoom = 1;
  renderGraph(true);
  await sleep(800);
  await moveToEl(card, 300, 600);
  await glide(1.0, 0.9, 3400);
  await sleep(900);
  cur.style.opacity = '0';
  await sleep(900);
  window.__filmDone = true;
})().catch(e => { window.__filmError = String(e && e.stack || e); });
`;

/* ------------------------------------------------------------------ main */
async function main() {
  await fs.rm(WORK, {recursive: true, force: true});
  await fs.mkdir(FRAMES, {recursive: true});
  await fs.mkdir(path.dirname(OUT), {recursive: true});

  const port = 9333 + Math.floor(Math.random() * 300);
  const profile = path.join(WORK, 'profile');
  const child = spawn(CHROME, [
    '--headless=new',
    `--remote-debugging-port=${port}`,
    `--user-data-dir=${profile}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-extensions',
    '--disable-features=Translate,MediaRouter',
    '--hide-scrollbars',
    `--window-size=${W},${H}`,
    '--allow-file-access-from-files',
    'about:blank'
  ], {stdio: ['ignore', 'ignore', 'pipe']});

  let stderr = '';
  child.stderr.on('data', d => { stderr += d.toString(); });

  const bail = async code => {
    child.kill('SIGKILL');
    await fs.rm(WORK, {recursive: true, force: true}).catch(() => {});
    process.exit(code);
  };

  try {
    const info = await waitForHttp(`http://127.0.0.1:${port}/json/version`);
    const cdp = await CDP.connect(info.webSocketDebuggerUrl);

    const {targetId} = await cdp.send('Target.createTarget', {url: 'about:blank'});
    const {sessionId} = await cdp.send('Target.attachToTarget', {targetId, flatten: true});

    await cdp.send('Page.enable', {}, sessionId);
    await cdp.send('Runtime.enable', {}, sessionId);
    await cdp.send('Emulation.setDeviceMetricsOverride',
      {width: W, height: H, deviceScaleFactor: 1, mobile: false}, sessionId);

    const loaded = new Promise(res => cdp.on('Page.loadEventFired', res, sessionId));
    await cdp.send('Page.navigate', {url: DEMO_URL}, sessionId);
    await loaded;

    // wait for the page module to expose its API
    for (let i = 0; i < 100; i++) {
      const r = await cdp.send('Runtime.evaluate',
        {expression: 'typeof setStep === "function" && typeof paint === "function"', returnByValue: true}, sessionId);
      if (r.result.value) break;
      await sleep(100);
    }

    const frames = [];
    await cdp.send('Page.startScreencast',
      {format: 'jpeg', quality: 82, maxWidth: W, maxHeight: H, everyNthFrame: 1}, sessionId);

    cdp.on('Page.screencastFrame', ({data, metadata, sessionId: frameSession}) => {
      // ack first, so Chrome keeps the frames coming, then persist off the hot path
      cdp.send('Page.screencastFrameAck', {sessionId: frameSession}, sessionId).catch(() => {});
      const idx = frames.length + 1;
      const file = path.join(FRAMES, `f${String(idx).padStart(6, '0')}.jpg`);
      frames.push({file, t: metadata.timestamp});
      fs.writeFile(file, Buffer.from(data, 'base64')).catch(() => {});
    }, sessionId);

    await cdp.send('Runtime.evaluate', {expression: FILM, awaitPromise: false}, sessionId);

    const t0 = Date.now();
    let done = false;
    while (Date.now() - t0 < 180000) {
      await sleep(500);
      const r = await cdp.send('Runtime.evaluate', {
        expression: 'JSON.stringify({d: !!window.__filmDone, e: window.__filmError || null})',
        returnByValue: true
      }, sessionId);
      const s = JSON.parse(r.result.value || '{}');
      if (s.e) throw new Error(`film failed: ${s.e}`);
      if (s.d) { done = true; break; }
      process.stdout.write(`\r  recording… ${((Date.now() - t0) / 1000).toFixed(1)}s  ${frames.length} frames`);
    }
    if (!done) throw new Error('film did not finish in time');

    await sleep(800);
    await cdp.send('Page.stopScreencast', {}, sessionId);
    await sleep(1500);   // let pending frame writes land
    console.log(`\n  captured ${frames.length} frames over ${((Date.now() - t0) / 1000).toFixed(1)}s`);
    await cdp.send('Browser.close').catch(() => {});
    cdp.close();

    if (frames.length < 30) throw new Error('not enough frames captured');

    /* --- assemble ---------------------------------------------------- */
    const listPath = path.join(WORK, 'list.txt');
    const lines = [];
    for (let i = 0; i < frames.length; i++) {
      const dur = Math.max(1 / 120, (frames[i + 1]?.t ?? frames[i].t + 0.6) - frames[i].t);
      lines.push(`file '${frames[i].file}'`, `duration ${dur.toFixed(4)}`);
    }
    lines.push(`file '${frames[frames.length - 1].file}'`, 'duration 1.2');
    await fs.writeFile(listPath, lines.join('\n') + '\n');

    await new Promise((res, rej) => {
      const ff = spawn('ffmpeg', [
        '-y', '-hide_banner', '-loglevel', 'error',
        '-f', 'concat', '-safe', '0', '-i', listPath,
        '-vf', `fps=${FPS},scale=in_range=full:out_range=tv,format=yuv420p`,
        '-pix_fmt', 'yuv420p', '-color_range', 'tv',
        '-c:v', 'libx264', '-preset', 'slow', '-crf', '17',
        '-profile:v', 'high', '-level', '4.2',
        '-r', String(FPS), '-movflags', '+faststart',
        OUT
      ], {stdio: ['ignore', 'inherit', 'inherit']});
      ff.on('exit', code => code === 0 ? res() : rej(new Error(`ffmpeg exited ${code}`)));
    });

    const stat = await fs.stat(OUT);
    console.log(`  ▶ ${OUT}  (${(stat.size / 1048576).toFixed(1)} MB)`);
    await fs.rm(WORK, {recursive: true, force: true});
    process.exit(0);
  } catch (err) {
    console.error('\n' + (err.stack || err.message));
    if (stderr.trim()) console.error(stderr.trim().split('\n').slice(-5).join('\n'));
    await bail(1);
  }
}

main();
