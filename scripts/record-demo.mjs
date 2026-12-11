#!/usr/bin/env node
/**
 * Record the Relskills product demo.
 *
 *   node scripts/record-demo.mjs [format] [--out=path] [--preview]
 *
 * formats
 *   square   (default) 1080x1080, full walkthrough, no captions
 *   wide                1920x1080, full walkthrough, captions in a side panel
 *   short               1080x1080, ~30 s cut, captions under the app
 *
 * The demo page is driven in headless Chrome over CDP and recorded with
 * Page.startScreencast by scripts/lib/film.mjs, so nothing here is a mock-up:
 * the video is the real page, clicked and typed into.
 *
 * Requires: a Chromium/Chrome binary (CHROME_BIN or Brave), ffmpeg on PATH and
 * the app serving the demo (DEMO_URL, default http://127.0.0.1:5000/...).
 */

import path from 'node:path';
import {record} from './lib/film.mjs';

const DEMO_URL = process.env.DEMO_URL || 'http://127.0.0.1:5000/demos/demoday.html';

/* ------------------------------------------------------------- formats */
const FORMATS = {
  square: {
    width: 1080, height: 1080, out: 'recordings/demo.mp4', film: 'full',
    cfg: {
      layout: 'bleed', captions: null, padX: 20, padY: 20, pointer: 20, openZ: 0.88,
      bg: 'linear-gradient(160deg,#f7f8fc 0%,#eceff7 55%,#e6eaf4 100%)',
      shadow: '0 24px 70px rgba(30,41,59,.20),0 2px 8px rgba(30,41,59,.06)'
    }
  },
  wide: {
    width: 1920, height: 1080, out: 'recordings/demo-16x9.mp4', film: 'full',
    cfg: {
      layout: 'side', captions: 'side', panel: 600, padX: 64, padY: 40, pointer: 26, openZ: 0.88,
      bg: 'radial-gradient(115% 100% at 8% 0%,#fbfcff 0%,#f1f4fa 48%,#e6ebf6 100%)',
      shadow: '0 36px 90px rgba(15,23,42,.18),0 4px 14px rgba(15,23,42,.06)'
    }
  },
  short: {
    width: 1080, height: 1080, out: 'recordings/demo-30s.mp4', film: 'short',
    cfg: {
      layout: 'bar', captions: 'bar',
      padX: 76, padTop: 84, capH: 150, gap: 44, padBottom: 56, pointer: 20, openZ: 0.9,
      bg: 'linear-gradient(165deg,#f8f9fd 0%,#eef1f9 60%,#e6ebf7 100%)',
      shadow: '0 28px 70px rgba(30,41,59,.18),0 2px 8px rgba(30,41,59,.05)'
    }
  }
};

/* -------------------------------------------------------------- prelude */
/* Runs inside the page. Keeps the demo untouched: all film dressing and the
   cursor live only here. No template literals below — this is a raw string. */
const PRELUDE = String.raw`
const cfg = window.__filmCfg;
const sleep = ms => new Promise(r => setTimeout(r, ms));
const $ = s => document.querySelector(s);
const card = document.querySelector('.demo-card');
const svg = document.getElementById('graph');

/* --- dress the page ------------------------------------------------ */
const style = document.createElement('style');
style.textContent = [
  'html,body{margin:0!important;height:100%!important;overflow:hidden!important;background:' + cfg.bg + '!important}',
  'body{cursor:none!important}',
  '.demo-shell{display:block!important;height:100%!important;min-height:0!important;padding:0!important;overflow:hidden!important;background:transparent!important}',
  '.demo-card{position:fixed!important;left:0;top:0;margin:0!important;width:640px!important;',
  'max-width:none!important;min-width:0!important;transform-origin:0 0!important;box-shadow:' + cfg.shadow + '!important}',
  '#film-cursor{position:fixed;left:-100px;top:-100px;z-index:99999;pointer-events:none;opacity:0;',
  'transition:left .4s cubic-bezier(.22,.68,.24,1),top .4s cubic-bezier(.22,.68,.24,1),transform .1s ease,opacity .5s ease;',
  'transform:translate(-1px,-1px);filter:drop-shadow(0 3px 5px rgba(2,6,23,.3))}',
  '#film-cursor.press{transform:translate(-1px,-1px) scale(.78)}',
  '#film-ring{position:fixed;width:' + (cfg.pointer * 1.3) + 'px;height:' + (cfg.pointer * 1.3) + 'px;',
  'margin:' + (-cfg.pointer * 0.65) + 'px 0 0 ' + (-cfg.pointer * 0.65) + 'px;border-radius:50%;',
  'border:2px solid rgba(102,126,234,.95);z-index:99998;pointer-events:none;opacity:0}',
  '#film-ring.go{animation:filmRing .55s ease-out}',
  '@keyframes filmRing{0%{opacity:.9;transform:scale(.25)}100%{opacity:0;transform:scale(2.5)}}',

  /* captions — shared */
  '#film-cap{position:fixed;z-index:90000;font-family:var(--font);overflow:hidden}',
  '.cap-mark{display:flex;align-items:center;justify-content:center;border-radius:11px;',
  'background:linear-gradient(135deg,#667eea,#764ba2);box-shadow:0 8px 22px rgba(102,126,234,.38)}',

  /* captions — side panel (16:9) */
  '#film-cap.side{left:0;top:0;width:' + cfg.panel + 'px;height:100%;color:#fff;',
  'background:linear-gradient(168deg,#0a1120 0%,#101a31 55%,#141d3a 100%)}',
  '#film-cap.side .cap-glow{position:absolute;left:-200px;top:-240px;width:620px;height:620px;border-radius:50%;',
  'background:radial-gradient(closest-side,rgba(102,126,234,.40),rgba(118,75,162,.12) 60%,transparent 72%)}',
  '#film-cap.side .cap-dots{position:absolute;inset:0;',
  'background-image:radial-gradient(rgba(148,163,184,.16) 1px,transparent 1px);background-size:26px 26px}',
  '#film-cap.side .cap-brand{position:absolute;left:64px;top:70px;display:flex;align-items:center;gap:14px}',
  '#film-cap.side .cap-mark{width:38px;height:38px}',
  '#film-cap.side .cap-word{display:block;font-size:21px;font-weight:700;letter-spacing:-.02em;color:#f8fafc;line-height:1.1}',
  '#film-cap.side .cap-tag{display:block;margin-top:4px;font-size:10px;font-weight:600;letter-spacing:.14em;',
  'text-transform:uppercase;color:#5f6f8a}',
  '#film-cap.side .cap-body{position:absolute;left:64px;right:52px;top:50%;transform:translateY(-50%)}',
  '#film-cap.side .cap-kicker{display:flex;align-items:center;gap:10px;font-size:11.5px;font-weight:700;',
  'letter-spacing:.18em;text-transform:uppercase;color:#a5b4fc;margin-bottom:20px}',
  '#film-cap.side .cap-kicker::before{content:"";width:24px;height:2px;border-radius:2px;',
  'background:linear-gradient(90deg,#818cf8,#c084fc)}',
  '#film-cap.side .cap-kicker.empty{display:none}',
  '#film-cap.side .cap-title{font-size:39px;line-height:1.22;font-weight:600;letter-spacing:-.025em;color:#f8fafc}',
  '#film-cap.side .cap-sub{margin-top:20px;font-size:16.5px;line-height:1.6;color:#94a3b8}',
  '#film-cap.side .cap-steps{position:absolute;left:64px;bottom:62px;display:flex;gap:26px;align-items:center}',
  '#film-cap.side .cap-steps span{display:flex;align-items:center;gap:8px;font-size:12px;font-weight:600;color:#475569}',
  '#film-cap.side .cap-steps i{width:6px;height:6px;border-radius:50%;background:#334155;transition:background .3s}',
  '#film-cap.side .cap-steps span.on{color:#e2e8f0}',
  '#film-cap.side .cap-steps span.on i{background:linear-gradient(135deg,#818cf8,#c084fc);',
  'box-shadow:0 0 0 4px rgba(129,140,248,.16)}',

  /* captions — bar (square social cut) */
  '#film-cap.bar{color:#0b1220}',
  '#film-cap.bar .cap-glow,#film-cap.bar .cap-dots,#film-cap.bar .cap-brand{display:none}',
  '#film-cap.bar .cap-kicker{display:flex;align-items:center;gap:9px;font-size:12px;font-weight:700;',
  'letter-spacing:.16em;text-transform:uppercase;color:#5b6bd8;margin-bottom:10px}',
  '#film-cap.bar .cap-kicker::before{content:"";width:20px;height:2px;border-radius:2px;',
  'background:linear-gradient(90deg,#667eea,#764ba2)}',
  '#film-cap.bar .cap-kicker.empty{display:none}',
  '#film-cap.bar .cap-title{font-size:37px;line-height:1.16;font-weight:600;letter-spacing:-.03em;color:#0b1220}',
  '#film-cap.bar .cap-sub{margin-top:8px;font-size:17px;line-height:1.4;color:#64748b}',
  '#film-cap.bar .cap-steps{display:none}',
  cfg.captions ? '.demo-steps{display:none!important}' : ''
].join('');
document.head.appendChild(style);

const cur = document.createElement('div');
cur.id = 'film-cursor';
cur.innerHTML = '<svg viewBox="0 0 20 22" width="' + cfg.pointer + '" height="' + (cfg.pointer * 1.1) + '">' +
  '<path d="M1 1 L1 17.2 L5.6 12.9 L8.6 19.6 L11.6 18.2 L8.6 11.7 L15 11.4 Z" fill="#fff" ' +
  'stroke="#0f172a" stroke-width="1.5" stroke-linejoin="round"/></svg>';
document.body.appendChild(cur);
const ring = document.createElement('div');
ring.id = 'film-ring';
document.body.appendChild(ring);

/* --- place the app card -------------------------------------------- */
const cw = card.offsetWidth;
const ch = card.offsetHeight;
let scale, cardX, cardY;
if (cfg.layout === 'side') {
  const availW = cfg.vw - cfg.panel - 2 * cfg.padX;
  const availH = cfg.vh - 2 * cfg.padY;
  scale = Math.min(availW / cw, availH / ch);
  cardX = cfg.panel + (cfg.vw - cfg.panel - cw * scale) / 2;
  cardY = (cfg.vh - ch * scale) / 2;
} else if (cfg.layout === 'bar') {
  const availW = cfg.vw - 2 * cfg.padX;
  const availH = cfg.vh - cfg.padTop - cfg.gap - cfg.capH - cfg.padBottom;
  scale = Math.min(availW / cw, availH / ch);
  cardX = (cfg.vw - cw * scale) / 2;
  cardY = cfg.padTop + Math.max(0, (availH - ch * scale) / 2);
} else {
  scale = Math.min((cfg.vw - 2 * cfg.padX) / cw, (cfg.vh - 2 * cfg.padY) / ch);
  cardX = (cfg.vw - cw * scale) / 2;
  cardY = (cfg.vh - ch * scale) / 2;
}
card.style.transform = 'scale(' + scale + ')';
card.style.left = cardX + 'px';
card.style.top = cardY + 'px';

/* --- captions ------------------------------------------------------- */
let capEl = null, capKicker, capTitle, capSub, capBody, capFirst = true;
if (cfg.captions) {
  capEl = document.createElement('div');
  capEl.id = 'film-cap';
  capEl.className = cfg.captions;
  capEl.innerHTML = [
    '<div class="cap-glow"></div><div class="cap-dots"></div>',
    '<div class="cap-brand"><span class="cap-mark">',
      '<svg viewBox="0 0 24 24" width="20" height="20"><g fill="none" stroke="#fff" stroke-width="1.7" ',
      'stroke-linecap="round"><path d="M12 6.5v11"/><path d="M12 12l6 4.5"/><path d="M12 12l-6 4.5"/></g>',
      '<circle cx="12" cy="5" r="2.3" fill="#fff"/><circle cx="6" cy="18.6" r="2.3" fill="#fff"/>',
      '<circle cx="18" cy="18.6" r="2.3" fill="#fff"/></svg></span>',
      '<span><span class="cap-word">Relskills</span>',
      '<span class="cap-tag">knowledge graph of skills</span></span></div>',
    '<div class="cap-body"><div class="cap-in"><div class="cap-kicker"></div><div class="cap-title"></div>',
      '<div class="cap-sub"></div></div></div>',
    '<div class="cap-steps"><span data-n="1"><i></i>Browse</span><span data-n="2"><i></i>Search</span>',
      '<span data-n="3"><i></i>Ask</span><span data-n="4"><i></i>Org</span>',
      '<span data-n="5"><i></i>Network</span><span data-n="6"><i></i>Admin</span></div>'
  ].join('');
  document.body.appendChild(capEl);
  if (cfg.layout === 'bar') {
    capEl.style.left = cfg.padX + 'px';
    capEl.style.top = (cardY + ch * scale + cfg.gap) + 'px';
    capEl.style.width = (cfg.vw - 2 * cfg.padX) + 'px';
    capEl.style.height = cfg.capH + 'px';
  }
  capKicker = capEl.querySelector('.cap-kicker');
  capTitle = capEl.querySelector('.cap-title');
  capSub = capEl.querySelector('.cap-sub');
  capBody = capEl.querySelector('.cap-in');
}

const cap = (kicker, title, sub, step) => {
  if (!capEl) return;
  capKicker.textContent = kicker || '';
  capKicker.classList.toggle('empty', !kicker);
  capTitle.textContent = title || '';
  capSub.textContent = sub || '';
  capSub.style.display = sub ? '' : 'none';
  capEl.querySelectorAll('.cap-steps span').forEach(el => {
    el.classList.toggle('on', String(step) === el.dataset.n);
  });
  if (capFirst) capFirst = false;   // the opening caption is on screen from frame one
  else capBody.animate(
    [{opacity: 0, transform: 'translateY(14px)'}, {opacity: 1, transform: 'translateY(0)'}],
    {duration: 620, easing: 'cubic-bezier(.22,.68,.24,1)', fill: 'both'});
};

/* --- pointer -------------------------------------------------------- */
const place = (x, y) => { cur.style.left = x + 'px'; cur.style.top = y + 'px'; };
const moveToEl = async (el, dy = 0, ms = 400) => {
  const b = el.getBoundingClientRect();
  place(b.left + b.width / 2, b.top + b.height / 2 + dy);
  await sleep(ms);
};
const moveToNode = async (id, ms = 400) => {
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
  ring.style.left = cur.style.left;
  ring.style.top = cur.style.top;
  ring.classList.remove('go');
  void ring.offsetWidth;
  ring.classList.add('go');
  await sleep(110);
  cur.classList.remove('press');
  await sleep(120);
};
const clickEl = async (el, dy = 0) => {
  await moveToEl(el, dy);
  await click();
  el.dispatchEvent(new MouseEvent('click', {bubbles: true}));
  await sleep(150);
};
const clickNode = async id => {
  await moveToNode(id);
  await click();
  pickNode(id);
  await sleep(150);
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
const clearField = el => {
  el.value = '';
  el.dispatchEvent(new Event('input', {bubbles: true}));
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

const resetDemo = step => {
  setStep(step || 1);
  S.messages = [];
  renderChat();
  setLang('en');
  clearFilters();
  const q = document.getElementById('q');
  clearField(q);
  S.q = '';
  S.focus = null;
  S.zoom = 1;
  renderGraph(true);
};

/* The recorder starts the clock: it waits until the page is dressed, starts
   the screencast, then sets __filmGo. Everything before is not recorded. */
const waitFor = async (fn, ms = 20000) => {
  const t0 = Date.now();
  while (!fn()) {
    if (Date.now() - t0 > ms) throw new Error('timed out waiting for the film start');
    await sleep(50);
  }
};
/* the page sits in its opening frame before the clock starts, so the first
   captured frame is the opening shot no matter when it lands */
resetDemo(1);
S.view = {x: W / 2, y: H / 2, z: cfg.openZ, cx: W / 2, cy: H / 2};
paint();
window.__filmReady = true;
await waitFor(() => window.__filmGo);
requestAnimationFrame(() => requestAnimationFrame(() => {
  window.__filmStarted = performance.timeOrigin / 1000 + performance.now() / 1000;
}));
`;

/* ------------------------------------------------------------ long cut */
const FULL = String.raw`
/* 00 · the whole graph ------------------------------------------------ */
place(cfg.vw - 8, cfg.vh - 8);
cap(null, 'Every person, skill, team and project — in one graph.',
  'Relskills turns your skill inventory into a graph you can ask questions of.', 0);
await sleep(500);
cur.style.opacity = '1';
await sleep(1500);
await glide(0.88, 1.02, 5600);
await sleep(1400);

/* 01 · browse by skill ------------------------------------------------ */
cap('01 · Browse by skill', 'Pick a skill. See everyone who has it.',
  'The Filters panel narrows ' + nodes.length + ' nodes down to the people behind Python.', 1);
await clickEl($('#f-skill'));
await sleep(320);
$('#f-skill').value = 'Python';
$('#f-skill').dispatchEvent(new Event('change', {bubbles: true}));
await sleep(900);
await clickEl($('#filters .btn-primary'));
await sleep(4000);

cap('01 · Browse by skill', 'Open any node.',
  'Its people, teams and related skills stay lit — everything else dims.', 1);
await clickNode('skill_1');
await sleep(3200);

/* 02 · search the graph ----------------------------------------------- */
setStep(2);
S.q = '';
S.focus = null;
S.zoom = 1;
const q = document.getElementById('q');
clearField(q);
renderGraph(true);
await sleep(900);
cap('02 · Search the graph', 'Type a name or a skill.',
  'Matches and their neighbours light up in the header search.', 2);
await moveToEl(q, 0, 420);
await click();
await typeInto(q, 'python', 115);
await sleep(3400);

cap('02 · Search the graph', 'Any term works.',
  'kubernetes → the platform team and everyone around it.', 2);
clearField(q);
await sleep(900);
await typeInto(q, 'kubernetes', 85);
await sleep(3300);
clearField(q);
await sleep(1200);

/* 03 · ask in plain English ------------------------------------------- */
setStep(3);
S.messages = [];
renderChat();
S.focus = null;
renderGraph(true);
await sleep(1100);
cap('03 · Ask in plain English', 'Ask the graph a question.',
  'No Cypher needed — just type what you want to know.', 3);
const chatIn = document.getElementById('chatInput');
await moveToEl(chatIn, 0, 420);
await click();
await typeInto(chatIn, 'Who knows Python?', 85);
await sleep(500);
await clickEl($('.chat-in button'));
await sleep(3800);

cap('03 · Ask in plain English', 'Follow up.',
  'People, skills, departments and projects — the chat finds them.', 3);
await moveToEl(chatIn, 0, 380);
await click();
await typeInto(chatIn, 'Who works in Engineering?', 55);
await sleep(400);
await clickEl($('.chat-in button'));
await sleep(4200);

cap('03 · Cypher is admin-only', 'Raw Cypher needs the admin token.',
  'A viewer gets “admin token required”; the last step signs in as admin.', 3);
await clickEl($('#m-cy'));
await sleep(600);
await typeInto(chatIn, 'MATCH (e:Employee)-[:PROFICIENT_IN]->(s:Skill {name: "Go"}) RETURN e.name', 26);
await sleep(400);
await clickEl($('.chat-in button'));
await sleep(3600);

/* 04 · the org chart -------------------------------------------------- */
setStep(4);
await sleep(1100);
cap('04 · See the org chart', 'Every team, its people and its reporting lines.',
  'One click from the graph: departments, reporting trees and team members.', 4);
await sleep(4800);

/* 05 · the network view ----------------------------------------------- */
setStep(5);
await sleep(1200);
cap('05 · Explore the network view', 'The same graph, with a toolbar.',
  'Fit, physics, zoom and relationship labels — all one click away.', 5);
await clickEl($('#btnLabels'));
await sleep(1900);
await clickEl($('#btnPhysics'));
await sleep(3000);

cap('EN · FR · IT · DE', 'The whole workspace, localised.',
  'Interface, answers and questions — in four languages.', 3);
await clickEl($('#langs button:nth-child(2)'));
await sleep(4400);
await clickEl($('#langs button:nth-child(4)'));
await sleep(3200);
await clickEl($('#langs button:nth-child(1)'));
await sleep(1800);

/* 06 · sign in as admin ----------------------------------------------- */
setStep(6);
await sleep(1400);
cap('06 · Sign in as admin', 'One token, two roles.',
  'Continue as viewer, or sign in to unlock writes and raw Cypher.', 6);
await sleep(2200);
await clickEl($('#loginAdminGo'));
await sleep(3200);
cap('06 · Sign in as admin', 'Cypher, now unlocked.',
  'The chip turns Admin; the same query returns people and highlights them.', 6);
await sleep(3000);

/* outro --------------------------------------------------------------- */
cap('Explore', 'Filter, search, ask — or pan freely.',
  'Fit View and Redo Layout are one click away.', 0);
setMode('natural');
setStep(3);
await sleep(900);
await clickEl($('.chat-hd'));
await sleep(1000);
await clickEl($('#filters .btn-second'));
await sleep(1400);
await clickEl($('.controls button:nth-child(2)'));
await sleep(1700);
await clickEl($('.controls button:nth-child(1)'));
await sleep(2400);

cap(null, 'Relskills', 'A knowledge graph of skills, teams and projects.', 0);
resetDemo(1);
POS = layout(0);
renderGraph(true);
S.view = {x: W / 2, y: H / 2, z: 1.0, cx: W / 2, cy: H / 2};
paint();
cur.style.opacity = '0';
await sleep(600);
await glide(1.0, 0.9, 3200);
await sleep(1300);
`;

/* ------------------------------------------------------------- 30 s cut */
const SHORT = String.raw`
/* opening ------------------------------------------------------------- */
place(cfg.vw - 6, cfg.vh - 6);
cap(null, 'Every skill in one graph.', 'And every person behind it.', 0);
await sleep(500);
cur.style.opacity = '1';
await sleep(1200);
await glide(0.9, 1.0, 2100);
await sleep(500);

/* 01 · browse by skill ------------------------------------------------ */
cap('01 · Browse by skill', 'Pick Python.', 'Everyone who has the skill lights up.', 1);
await clickEl($('#f-skill'));
await sleep(260);
$('#f-skill').value = 'Python';
$('#f-skill').dispatchEvent(new Event('change', {bubbles: true}));
await sleep(620);
await clickEl($('#filters .btn-primary'));
await sleep(2500);

/* 02 · search the graph ----------------------------------------------- */
setStep(2);
S.q = '';
S.focus = null;
S.zoom = 1;
const q = document.getElementById('q');
clearField(q);
renderGraph(true);
await sleep(800);
cap('02 · Search the graph', 'Search any name or skill.', 'Matches and their neighbours light up.', 2);
await moveToEl(q, 0, 380);
await click();
await typeInto(q, 'python', 95);
await sleep(1550);
clearField(q);
await sleep(320);
await typeInto(q, 'kubernetes', 80);
await sleep(1550);
clearField(q);
await sleep(420);

/* 03 · ask in plain English ------------------------------------------- */
setStep(3);
S.messages = [];
renderChat();
S.focus = null;
renderGraph(true);
await sleep(800);
cap('03 · Ask in plain English', 'Ask a question.', 'The answer is people, skills and teams.', 3);
const chatIn = document.getElementById('chatInput');
await moveToEl(chatIn, 0, 380);
await click();
await typeInto(chatIn, 'Who knows Python?', 78);
await sleep(320);
await clickEl($('.chat-in button'));
await sleep(3000);

cap('03 · Ask in plain English', 'Follow-ups work too.', 'Ask about a department, a project or a skill.', 3);
await moveToEl(chatIn, 0, 340);
await click();
await typeInto(chatIn, 'Who works in Engineering?', 40);
await sleep(280);
await clickEl($('.chat-in button'));
await sleep(2900);

/* 04 · org chart + network view ---------------------------------------- */
setStep(4);
await sleep(700);
cap('04 · Org chart', 'Teams, people, reporting lines.', '', 4);
await sleep(1900);
setStep(5);
await sleep(700);
cap('05 · Network view', 'Filters, toolbar, query chat.', '', 5);
await clickEl($('#btnLabels'));
await sleep(1400);

setStep(6);
await sleep(900);
cap('06 · Sign in as admin', 'Raw Cypher is admin-only.', '', 6);
await clickEl($('#loginAdminGo'));
await sleep(2200);

/* outro ---------------------------------------------------------------- */
cap(null, 'Relskills', 'A knowledge graph of skills, teams and projects.', 0);
resetDemo(1);
S.view = {x: W / 2, y: H / 2, z: 1.0, cx: W / 2, cy: H / 2};
paint();
cur.style.opacity = '0';
await sleep(500);
await glide(1.0, 0.92, 1900);
await sleep(900);
`;

/* -------------------------------------------------------------- preview */
const PREVIEW = String.raw`
place(cfg.vw * 0.5, cfg.vh * 0.6);
cur.style.opacity = '1';
cap('01 · Browse by skill', 'Pick a skill. See everyone who has it.',
  'The Filters panel narrows ' + nodes.length + ' nodes down to the people behind Python.', 1);
await sleep(4500);
`;

/* ------------------------------------------------------------------ main */
const buildFilm = (cfg, body) => `
window.__filmDone = false;
window.__filmError = null;
window.__filmCfg = ${JSON.stringify(cfg)};
(async () => {
${PRELUDE}
${body}
  window.__filmDone = true;
})().catch(e => { window.__filmError = String(e && e.stack || e); });
`;

async function main() {
  const args = process.argv.slice(2);
  const preview = args.includes('--preview');
  const outArg = args.find(a => a.startsWith('--out='));
  const name = args.find(a => !a.startsWith('-')) || 'square';
  const preset = FORMATS[name];
  if (!preset) {
    console.error(`unknown format "${name}" — use one of: ${Object.keys(FORMATS).join(', ')}`);
    process.exit(2);
  }

  const cfg = {...preset.cfg, vw: preset.width, vh: preset.height};
  const body = preview ? PREVIEW : preset.film === 'short' ? SHORT : FULL;
  const out = outArg
    ? outArg.slice('--out='.length)
    : preview ? `recordings/preview-${name}.mp4` : preset.out;

  console.log(`  ${name} · ${preset.width}x${preset.height} → ${path.resolve(out)}`);
  const r = await record({
    width: preset.width,
    height: preset.height,
    url: DEMO_URL,
    film: buildFilm(cfg, body),
    out,
    quality: preset.quality || 82,
    crf: preset.crf || (name === 'wide' ? 18 : 17)
  });
  console.log(`  ▶ ${r.out}\n    ${r.seconds.toFixed(1)}s · ${r.frames} frames · ` +
    `${(r.bytes / 1048576).toFixed(1)} MB`);
}

main().catch(err => {
  console.error('\n' + (err.stack || err.message));
  process.exit(1);
});
