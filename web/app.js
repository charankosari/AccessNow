'use strict';
/* AccessNow web viewer – works in any modern desktop or mobile browser. */

// ====================================================================
// SHA-256 / HMAC (pure JS so it also works on plain http:// LAN pages,
// where crypto.subtle is unavailable)
// ====================================================================
const K256 = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2]);

function sha256(data) {
  const len = data.length;
  const padLen = (((len + 9) + 63) >> 6) << 6;
  const m = new Uint8Array(padLen);
  m.set(data);
  m[len] = 0x80;
  const dv = new DataView(m.buffer);
  dv.setUint32(padLen - 8, Math.floor(len / 0x20000000));
  dv.setUint32(padLen - 4, (len << 3) >>> 0);
  const H = new Uint32Array([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]);
  const W = new Uint32Array(64);
  for (let off = 0; off < padLen; off += 64) {
    for (let i = 0; i < 16; i++) W[i] = dv.getUint32(off + i * 4);
    for (let i = 16; i < 64; i++) {
      const a = W[i - 15], b = W[i - 2];
      const s0 = ((a >>> 7) | (a << 25)) ^ ((a >>> 18) | (a << 14)) ^ (a >>> 3);
      const s1 = ((b >>> 17) | (b << 15)) ^ ((b >>> 19) | (b << 13)) ^ (b >>> 10);
      W[i] = (W[i - 16] + s0 + W[i - 7] + s1) | 0;
    }
    let a = H[0], b = H[1], c = H[2], d = H[3], e = H[4], f = H[5], g = H[6], h = H[7];
    for (let i = 0; i < 64; i++) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const t1 = (h + S1 + ch + K256[i] + W[i]) | 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const t2 = (S0 + maj) | 0;
      h = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
    }
    H[0] += a; H[1] += b; H[2] += c; H[3] += d; H[4] += e; H[5] += f; H[6] += g; H[7] += h;
  }
  const out = new Uint8Array(32);
  const ov = new DataView(out.buffer);
  for (let i = 0; i < 8; i++) ov.setUint32(i * 4, H[i]);
  return out;
}

function concat(a, b) { const r = new Uint8Array(a.length + b.length); r.set(a); r.set(b, a.length); return r; }
function hmacSha256(key, msg) {
  if (key.length > 64) key = sha256(key);
  const k = new Uint8Array(64); k.set(key);
  const ipad = k.map(x => x ^ 0x36), opad = k.map(x => x ^ 0x5c);
  return sha256(concat(opad, sha256(concat(ipad, msg))));
}
const enc = new TextEncoder();
const toHex = b => Array.from(b, x => x.toString(16).padStart(2, '0')).join('');
const fromHex = s => new Uint8Array((s.match(/../g) || []).map(h => parseInt(h, 16)));
const deriveKey = (salt, pw) => sha256(enc.encode(salt + ':' + pw));

if (typeof module !== 'undefined') module.exports = { sha256, hmacSha256, toHex, deriveKey };
if (typeof document === 'undefined') { /* loaded by a test runner */ } else {

// ====================================================================
// Helpers & state
// ====================================================================
const $ = id => document.getElementById(id);
const isTouch = matchMedia('(pointer: coarse)').matches;          // phone / tablet
const hasTouch = isTouch || navigator.maxTouchPoints > 0;         // also touch-screen laptops
const S = {
  ws: null, id: '', pw: '', key: null, salt: '', name: '', connected: false, wantClose: false,
  cw: 0, ch: 0, zoom: 1, panX: 0, panY: 0, fit: 1,
  cursor: { x: 0.5, y: 0.5, visible: false }, localMoveAt: 0,
  monitors: [], monitor: 0, control: true, rightNext: false, autoSharp: false,
  stats: { frames: 0, bytes: 0, rtt: 0 },
  sticky: new Set(),
};
window.AccessNow = S; // handy for debugging from the browser console
const canvas = $('screen');
const g2d = canvas.getContext('2d', { alpha: false, desynchronized: true });
const stage = $('stage'), view = $('view'), rcursor = $('rcursor');

function send(obj) {
  if (S.ws && S.ws.readyState === 1) S.ws.send(JSON.stringify(obj));
}
function toast(msg, ms = 2500) {
  const t = $('toast'); t.textContent = msg; t.hidden = false;
  clearTimeout(toast._t); toast._t = setTimeout(() => t.hidden = true, ms);
}
const cleanId = s => (s || '').replace(/\D/g, '');
const prettyId = s => cleanId(s).replace(/(\d{3})(?=\d)/g, '$1 ');

// ====================================================================
// Home screen: recent devices, connect form
// ====================================================================
const store = {
  get recent() { try { return JSON.parse(localStorage.getItem('an_recent') || '[]'); } catch { return []; } },
  set recent(v) { localStorage.setItem('an_recent', JSON.stringify(v.slice(0, 12))); },
  get server() { return localStorage.getItem('an_server') || ''; },
  set server(v) { v ? localStorage.setItem('an_server', v) : localStorage.removeItem('an_server'); },
};

function renderRecent() {
  const list = store.recent;
  $('recentWrap').hidden = !list.length;
  const ul = $('recent'); ul.innerHTML = '';
  for (const r of list) {
    const li = document.createElement('li');
    li.innerHTML = '<span class="n"></span><button class="x" title="Forget">✕</button>';
    li.querySelector('.n').innerHTML = `<b></b><small></small>`;
    li.querySelector('b').textContent = r.name || 'Computer';
    li.querySelector('small').textContent = prettyId(r.id) + (r.key ? ' · password saved' : '');
    li.onclick = () => {
      $('devId').value = prettyId(r.id);
      $('devPw').value = '';
      if (r.key) connect(r.id, '', r); else $('devPw').focus();
    };
    li.querySelector('.x').onclick = e => {
      e.stopPropagation();
      store.recent = store.recent.filter(x => x.id !== r.id);
      renderRecent();
    };
    ul.appendChild(li);
  }
}

$('connectForm').onsubmit = e => {
  e.preventDefault();
  const id = cleanId($('devId').value);
  if (id.length < 6) { $('homeMsg').textContent = 'Enter the ID shown on the remote computer.'; return; }
  store.server = $('server').value.trim();
  connect(id, $('devPw').value.trim(), null); // the computer drops spaces around its password too
};
$('devId').addEventListener('input', e => {
  const pos = e.target.value.length;
  e.target.value = prettyId(e.target.value);
  e.target.setSelectionRange(pos + 1, pos + 1);
});

function wsBase() {
  let s = store.server || location.origin;
  if (!/^\w+:\/\//.test(s)) s = 'https://' + s;
  return s.replace(/^http/, 'ws').replace(/\/+$/, '');
}

// ====================================================================
// Connection
// ====================================================================
function connect(id, pw, saved) {
  S.id = id; S.pw = pw; S.saved = saved; S.wantClose = false; S.connected = false; S.byeMsg = '';
  $('homeMsg').className = 'msg'; $('homeMsg').textContent = 'Connecting…';
  $('connectBtn').disabled = true;
  let ws;
  try { ws = new WebSocket(`${wsBase()}/ws/viewer?id=${id}`); }
  catch (e) { return fail('Bad relay address: ' + e.message); }
  ws.binaryType = 'arraybuffer';
  S.ws = ws;
  ws.onmessage = ev => {
    if (typeof ev.data !== 'string') return onFrame(ev.data);
    let m; try { m = JSON.parse(ev.data); } catch { return; }
    onMessage(m);
  };
  ws.onclose = () => {
    if (S.ws !== ws) return;
    $('connectBtn').disabled = false;
    if (S.connected && !S.wantClose) {
      showOverlay(S.byeMsg || 'Connection lost.', true);
    } else if (!S.connected && !S.wantClose && !$('homeMsg').textContent.match(/password|offline|answer|locked/i)) {
      fail('Could not reach the device. Check the ID and that the remote app is running.');
    }
    S.connected = false;
    stopMic(false);
  };
  ws.onerror = () => {};
}

function fail(msg) {
  $('homeMsg').className = 'msg';
  $('homeMsg').textContent = msg;
  $('connectBtn').disabled = false;
  if (!$('session').hidden && !S.connected) leaveSession(false);
}

function onMessage(m) {
  switch (m.type) {
    case 'error': S.wantClose = true; fail(m.message || m.error); break;
    case 'hello': {
      S.salt = m.salt; S.name = m.name || 'Computer';
      let key = null;
      if (S.pw) key = deriveKey(m.salt, S.pw);
      else if (S.saved && S.saved.key && S.saved.salt === m.salt) key = fromHex(S.saved.key);
      if (!key) {
        S.wantClose = true; S.ws.close();
        if (S.saved) store.recent = store.recent.map(r => r.id === S.id ? { ...r, key: null } : r);
        fail('Enter the password shown on the remote computer.');
        $('devPw').focus();
        return;
      }
      S.key = key;
      send({ type: 'auth', hmac: toHex(hmacSha256(key, enc.encode(m.nonce))) });
      break;
    }
    case 'auth_fail':
      S.wantClose = true; S.ws.close();
      if (S.saved) store.recent = store.recent.map(r => r.id === S.id ? { ...r, key: null } : r);
      renderRecent();
      fail(m.reason === 'locked' ? `Too many wrong passwords. Try again in ${m.retry}s.` : 'Wrong password.');
      break;
    case 'ok': onConnected(m); break;
    case 'cursor':
      if (m.hidden) { S.cursor.visible = false; }
      else {
        S.cursor.visible = true;
        if (performance.now() - S.localMoveAt > 400) { S.cursor.x = m.x; S.cursor.y = m.y; }
      }
      drawCursor(); followCursor();
      break;
    case 'cursorInFrame': S.cursorInFrame = !!m.on; drawCursor(); break;
    case 'pong': S.stats.rtt = Math.round(performance.now() - m.ts); break;
    case 'bye': S.byeMsg = m.message || ''; break;
    case 'clip':
      if (m.auto) { clipFromRemote(m.text || ''); break; }
      $('clipText').value = m.text || '';
      $('clipDlg').hidden = false;
      if (navigator.clipboard && window.isSecureContext) navigator.clipboard.writeText(m.text || '').then(() => toast('Remote clipboard copied to this device'), () => {});
      break;
    case 'info': toast(m.message, m.ms); break;
    case 'sound':
      S.sound = !!m.on; updateSoundUi();
      toast(S.sound ? 'That computer now shares its sound' : 'That computer stopped sharing its sound', 2500);
      break;
    case 'voice': // the person there turned their microphone on or off
      VO.they = !!m.on; updateVoiceUi();
      if (VO.they) startSound();
      toast(VO.they ? 'The person at that computer turned on their microphone: you can hear them' : 'Their microphone is off again', 3500);
      break;
    case 'mic': // refused, or voice calls were switched off there
      if (!m.on) stopMic(false);
      if (m.message) toast(m.message, 4000);
      break;
    case 'control':
      S.control = !!m.on; updateControlUi();
      toast(S.control ? 'Remote control is ON – you can click and type' : 'Remote control was turned OFF – view only', 3500);
      break;
  }
}

function onConnected(m) {
  S.connected = true;
  S.control = m.control !== false;
  S.monitors = m.monitors || [];
  S.monitor = m.monitor || 0;
  // Linux Wayland: the pointer is already drawn into the picture, so don't draw a second one
  S.cursorInFrame = !!m.cursorInFrame;
  S.os = m.os || 'Windows';
  setupKeysForOs();
  $('homeMsg').textContent = '';
  $('connectBtn').disabled = false;
  // remember device
  const rec = { id: S.id, name: S.name, salt: S.salt, key: null, at: Date.now() };
  if ($('remember').checked || (S.saved && S.saved.key)) rec.key = toHex(S.key);
  store.recent = [rec, ...store.recent.filter(r => r.id !== S.id)];
  history.replaceState(null, '', '?id=' + S.id);

  $('home').hidden = true; $('session').hidden = false;
  updateControlUi();
  const sel = $('selMonitor'); sel.innerHTML = '';
  S.monitors.forEach(mon => {
    const o = document.createElement('option');
    o.value = mon.index; o.textContent = `${mon.label} · ${mon.width}×${mon.height}`;
    sel.appendChild(o);
  });
  sel.value = S.monitor; sel.hidden = S.monitors.length < 2;
  $('selMode').hidden = !hasTouch;
  $('btnKeyboard').hidden = !hasTouch;
  $('btnRight').hidden = !hasTouch;
  $('helpTouch').hidden = !hasTouch;
  stage.classList.toggle('mouse', !isTouch);
  const q = localStorage.getItem('an_q') || 'balanced';
  $('selQuality').value = q;
  $('selMode').value = localStorage.getItem('an_touch') || 'direct';
  S.autoSharp = false; setRightNext(false);
  send({ t: 'settings', preset: q, monitor: S.monitor });
  send({ t: 'clip_sync', on: clipSyncOn() });
  S.sound = m.sound;
  startSound(); setSoundWanted();
  VO.offered = !!m.voice; VO.they = false; updateVoiceUi();
  S.zoom = 1; S.panX = S.panY = 0;
  hideOverlay();
  if (!localStorage.getItem('an_help_seen')) { $('helpDlg').hidden = false; localStorage.setItem('an_help_seen', '1'); }
  else if (isTouch) toast('Tap = click · two fingers = scroll · pinch = zoom · ? = help', 4000);
  if (isTouch) setTimeout(() => { if ($('helpDlg').hidden) $('toolbar').classList.add('collapsed'); }, 8000);
}

function updateControlUi() {
  $('viewOnly').hidden = S.control;
  $('peerName').textContent = S.name + (S.control ? '' : ' · view only');
}
let viewOnlyHintAt = 0;
function viewOnlyHint() {
  if (S.control) return false;
  if (performance.now() - viewOnlyHintAt > 4000) { viewOnlyHintAt = performance.now(); toast('View only: control is turned off on that computer'); }
  return true;
}
function setRightNext(on) { S.rightNext = on; $('btnRight').classList.toggle('on', on); }

function leaveSession(closeWs = true) {
  S.wantClose = true;
  if (closeWs && S.ws) { send({ t: 'release' }); S.ws.close(); }
  S.connected = false;
  stopMic(false); VO.they = false;
  if (SND.gain) SND.gain.gain.value = 0;
  $('session').hidden = true; $('home').hidden = false;
  $('keybar').hidden = true; $('keysMenu').hidden = true; $('clipDlg').hidden = true; $('helpDlg').hidden = true; $('viewOnly').hidden = true;
  if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
  history.replaceState(null, '', location.pathname);
  renderRecent();
}

function showOverlay(text, buttons) {
  $('overlay').hidden = false; $('overlayText').textContent = text;
  $('overlayBtns').hidden = !buttons;
  document.querySelector('#overlay .spinner').hidden = !!buttons;
}
function hideOverlay() { $('overlay').hidden = true; }
$('reconnectBtn').onclick = () => { showOverlay('Reconnecting…'); connect(S.id, S.pw, S.key ? { id: S.id, salt: S.salt, key: toHex(S.key) } : S.saved); };
$('leaveBtn').onclick = () => leaveSession();

// ====================================================================
// Video frames
// ====================================================================
let drawChain = Promise.resolve();
const canBitmap = typeof createImageBitmap === 'function';

function decode(bytes) {
  const blob = new Blob([bytes], { type: 'image/jpeg' });
  if (canBitmap) return createImageBitmap(blob);
  return new Promise((res, rej) => {
    const img = new Image(); const url = URL.createObjectURL(blob);
    img.onload = () => { URL.revokeObjectURL(url); res(img); };
    img.onerror = rej; img.src = url;
  });
}

function onFrame(buf) {
  const dv = new DataView(buf);
  if (dv.getUint8(0) === 2) return onSound(dv);
  if (dv.getUint8(0) === 3) return onVoice(dv);
  if (dv.getUint8(0) !== 1) return;
  const w = dv.getUint16(1), h = dv.getUint16(3), seq = dv.getUint32(5), n = dv.getUint16(9);
  S.stats.bytes += buf.byteLength;
  let o = 11; const rects = [];
  for (let i = 0; i < n; i++) {
    const x = dv.getUint16(o), y = dv.getUint16(o + 2), len = dv.getUint32(o + 8);
    rects.push({ x, y, p: decode(new Uint8Array(buf, o + 12, len)) });
    o += 12 + len;
  }
  drawChain = drawChain.then(async () => {
    const imgs = await Promise.all(rects.map(r => r.p.catch(() => null)));
    if (w !== S.cw || h !== S.ch) { S.cw = canvas.width = w; S.ch = canvas.height = h; layout(); }
    imgs.forEach((im, i) => { if (im) { g2d.drawImage(im, rects[i].x, rects[i].y); if (im.close) im.close(); } });
    S.stats.frames++;
  }).catch(() => {}).then(() => send({ t: 'ack', seq }));
}

// ====================================================================
// Sound of the remote computer (when "Share sound" is on there)
// ====================================================================
const soundOn = () => localStorage.getItem('an_sound') !== '0';
const SND = { ctx: null, gain: null, next: 0, skipping: false };
const VO = { offered: false, they: false, mic: null, starting: false, next: 0, skipping: false };
const SND_DELAY = 0.12, SND_MAX = 0.35; // seconds buffered: to start with / before catching up

// IMA ADPCM, mirrors src/audio.rs
const ADPCM_STEPS = [7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97,
  107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060,
  1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845,
  8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767];
const ADPCM_INDEX = [-1, -1, -1, -1, 2, 4, 6, 8];
function decodeSound(dv, frames, channel, out) {
  let value = dv.getInt16(8 + channel * 4), index = dv.getUint8(10 + channel * 4);
  const shift = channel * 4;
  for (let i = 0; i < frames; i++) {
    const code = dv.getUint8(16 + i) >> shift & 15;
    const size = (2 * (code & 7) + 1) * ADPCM_STEPS[index] >> 3;
    value = Math.max(-32768, Math.min(32767, code & 8 ? value - size : value + size));
    index = Math.max(0, Math.min(88, index + ADPCM_INDEX[code & 7]));
    out[i] = value / 32768;
  }
}

function onSound(dv) {
  S.stats.bytes += dv.byteLength;
  const ctx = SND.ctx;
  if (!ctx || !soundOn() || dv.getUint8(1) !== 2) return;
  if (ctx.state !== 'running') return soundBlocked();
  const frames = dv.getUint16(2);
  playNext(SND, SND.gain, 2, frames, dv.getUint32(4), buf => {
    decodeSound(dv, frames, 0, buf.getChannelData(0));
    decodeSound(dv, frames, 1, buf.getChannelData(1));
  });
}

// Plays a packet right after the one before it. `track` remembers where that ends.
function playNext(track, to, channels, frames, rate, fill) {
  const ctx = SND.ctx, now = ctx.currentTime;
  // ran dry (or the first sound after silence): buffer a little, so small delays are not heard
  if (track.next < now + 0.005) track.next = now + SND_DELAY;
  // a slow moment delivered a lot at once: skip some, so the sound stays with the picture
  if (track.next - now > SND_MAX) track.skipping = true;
  if (track.skipping && track.next - now > SND_DELAY) return;
  track.skipping = false;
  const buf = ctx.createBuffer(channels, frames, rate);
  fill(buf);
  const src = ctx.createBufferSource();
  src.buffer = buf; src.connect(to); src.start(track.next);
  track.next += buf.duration;
}

// Browsers only start sound during a click, tap or key press.
let soundHintAt = -1e9;
function soundBlocked() {
  if (performance.now() - soundHintAt < 30000) return;
  soundHintAt = performance.now();
  toast(isTouch ? 'Tap the screen to hear the sound' : 'Click or press a key to hear the sound', 4000);
}
function startSound() {
  if (!soundOn() && !VO.they) return;
  if (!SND.ctx) {
    const AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) return;
    // the rate the sound arrives in, so the pieces join without clicks
    try { SND.ctx = new AC({ sampleRate: 48000 }); } catch { SND.ctx = new AC(); }
    SND.gain = SND.ctx.createGain(); SND.gain.connect(SND.ctx.destination);
    SND.gain.gain.value = soundOn() ? 1 : 0;
  }
  if (SND.ctx.state !== 'running') SND.ctx.resume().catch(() => {});
}
for (const ev of ['pointerdown', 'pointerup', 'touchend', 'click', 'keydown', 'submit']) {
  addEventListener(ev, () => {
    if ((S.connected || ev === 'submit' || ev === 'click') && (!SND.ctx || SND.ctx.state !== 'running')) startSound();
  }, true);
}
function setSoundWanted() {
  send({ t: 'sound', on: soundOn() });
  if (SND.gain) SND.gain.gain.value = soundOn() && S.connected ? 1 : 0; // what is buffered goes quiet at once
  updateSoundUi();
}
function updateSoundUi() {
  const b = $('btnSound');
  b.hidden = S.sound === undefined; // an older AccessNow on that computer
  b.textContent = S.sound && soundOn() ? '🔊' : '🔇';
  b.title = !S.sound ? 'Sound is not shared by that computer' : soundOn() ? 'Mute the sound' : 'Play the sound of that computer';
}
$('btnSound').onclick = () => {
  if (!S.sound) return toast('To hear that computer, turn on “Share sound” in its AccessNow window', 4000);
  localStorage.setItem('an_sound', soundOn() ? '0' : '1');
  startSound(); setSoundWanted();
  toast(soundOn() ? 'Sound on' : 'Sound muted on this device', 1500);
};

// ====================================================================
// Voice call: this microphone -> that computer's speakers, and back once the person there
// presses Talk. Same packets both ways, see src/voice.rs.
// ====================================================================
const VOICE_RATE = 16000, VOICE_PACKET = 320; // 20 ms
const VOICE_QUIET = 0.002, VOICE_HANG = 25;   // a pause / packets still sent after the last word

function onVoice(dv) {
  S.stats.bytes += dv.byteLength;
  const ctx = SND.ctx;
  if (!VO.they || dv.getUint8(1) !== 1) return;
  if (!ctx || ctx.state !== 'running') return soundBlocked();
  const frames = dv.getUint16(2), bytes = new Uint8Array(dv.buffer, 12);
  const st = { value: dv.getInt16(8), index: dv.getUint8(10) };
  playNext(VO, ctx.destination, 1, frames, dv.getUint32(4), buf => {
    const out = buf.getChannelData(0);
    for (let i = 0; i < frames; i++) out[i] = adpcmStep(st, bytes[i >> 1] >> (i & 1) * 4 & 15) / 32768;
  });
}
function adpcmStep(st, code) {
  const size = (2 * (code & 7) + 1) * ADPCM_STEPS[st.index] >> 3;
  st.value = Math.max(-32768, Math.min(32767, code & 8 ? st.value - size : st.value + size));
  st.index = Math.max(0, Math.min(88, st.index + ADPCM_INDEX[code & 7]));
  return st.value;
}
function voicePacket(st, samples) {
  const b = new Uint8Array(12 + VOICE_PACKET / 2), dv = new DataView(b.buffer);
  b[0] = 3; b[1] = 1; dv.setUint16(2, VOICE_PACKET); dv.setUint32(4, VOICE_RATE);
  dv.setInt16(8, st.value); b[10] = st.index;
  for (let i = 0; i < VOICE_PACKET; i++) {
    const diff = Math.max(-32768, Math.min(32767, Math.round(samples[i] * 32767))) - st.value;
    const code = Math.min(7, Math.floor(Math.abs(diff) * 4 / ADPCM_STEPS[st.index])) | (diff < 0 ? 8 : 0);
    adpcmStep(st, code);
    b[12 + (i >> 1)] |= code << (i & 1) * 4;
  }
  return b;
}

// Runs in the browser's audio thread, so it also keeps going while the tab is in the background.
const MIC_WORKLET = `registerProcessor('an-mic', class extends AudioWorkletProcessor {
  constructor() { super(); this.buf = new Float32Array(512); this.n = 0; }
  process(inputs) {
    const x = inputs[0][0];
    if (x) for (let i = 0; i < x.length; i++) {
      this.buf[this.n++] = x[i];
      if (this.n === this.buf.length) { this.port.postMessage(this.buf); this.n = 0; }
    }
    return true;
  }
});`;

async function startMic() {
  if (VO.mic || VO.starting) return;
  if (!window.isSecureContext || !navigator.mediaDevices || !window.AudioWorkletNode) {
    return toast('To talk, open AccessNow with its https:// internet address: browsers block the microphone on http:// addresses', 6000);
  }
  const ws = S.ws, mic = { stream: null, ctx: null };
  VO.starting = true;
  try {
    mic.stream = await navigator.mediaDevices.getUserMedia({
      audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 },
    });
    mic.ctx = new (window.AudioContext || window.webkitAudioContext)(); // at the microphone's own rate
    const url = URL.createObjectURL(new Blob([MIC_WORKLET], { type: 'text/javascript' }));
    try { await mic.ctx.audioWorklet.addModule(url); } finally { URL.revokeObjectURL(url); }
    if (mic.ctx.state !== 'running') await mic.ctx.resume();
    if (S.ws !== ws || !S.connected) throw null; // left while the browser was asking
  } catch (e) {
    closeMic(mic); VO.starting = false;
    if (!e) return;
    return toast(e.name === 'NotAllowedError' ? 'The microphone is blocked. Allow it for this page in the browser, then press 🎤 again'
      : e.name === 'NotFoundError' ? 'This device has no microphone' : 'Microphone: ' + (e.message || e.name), 6000);
  }
  // down to 16 kHz: remove what does not fit in there first, or it comes back as noise
  let node = mic.ctx.createMediaStreamSource(mic.stream);
  for (const q of [0.54, 1.31]) {
    const low = mic.ctx.createBiquadFilter();
    low.type = 'lowpass'; low.frequency.value = 7000; low.Q.value = 20 * Math.log10(q);
    node.connect(low); node = low;
  }
  const tap = new AudioWorkletNode(mic.ctx, 'an-mic', { channelCount: 1, channelCountMode: 'explicit' });
  node.connect(tap); tap.connect(mic.ctx.destination); // it outputs silence; unconnected it might not run
  const step = mic.ctx.sampleRate / VOICE_RATE, st = { value: 0, index: 0 };
  const packet = new Float32Array(VOICE_PACKET);
  let n = 0, at = 0, last = 0, quiet = 0;
  tap.port.onmessage = ev => {
    const x = ev.data;
    for (; at < x.length - 1; at += step) { // at -1..0: between the last sample before and the first one here
      const i = Math.floor(at), a = i < 0 ? last : x[i];
      packet[n++] = a + (x[i + 1] - a) * (at - i);
      if (n < VOICE_PACKET) continue;
      n = 0;
      let power = 0;
      for (const s of packet) power += s * s;
      quiet = Math.sqrt(power / VOICE_PACKET) < VOICE_QUIET ? quiet + 1 : 0;
      // a pause, or the connection is too slow: leave it out instead of getting later and later
      if (VO.mic === mic && quiet <= VOICE_HANG && ws.readyState === 1 && ws.bufferedAmount < 16000) ws.send(voicePacket(st, packet));
    }
    at -= x.length; last = x[x.length - 1];
  };
  mic.stream.getAudioTracks()[0].onended = () => { if (VO.mic === mic) { stopMic(); toast('The microphone was turned off', 2500); } };
  VO.mic = mic; VO.starting = false;
  send({ t: 'mic', on: true });
  updateVoiceUi();
  toast(VO.they ? 'Your microphone is on' : 'Your microphone is on: they hear you. To answer, they press Talk in their AccessNow window', 4000);
}
function closeMic(mic) {
  if (mic.stream) mic.stream.getTracks().forEach(t => t.stop());
  if (mic.ctx) mic.ctx.close().catch(() => {});
}
function stopMic(tell = true) {
  const mic = VO.mic;
  VO.mic = null;
  if (mic) { closeMic(mic); if (tell) send({ t: 'mic', on: false }); }
  updateVoiceUi();
}
function updateVoiceUi() {
  const b = $('btnMic');
  b.hidden = !VO.offered; // an older AccessNow on that computer, or not Windows
  b.classList.toggle('live', !!VO.mic);
  b.textContent = VO.mic ? '🎤 On' : '🎤';
  b.title = VO.mic ? 'Turn your microphone off' : 'Talk to the person at that computer';
  $('theyTalk').hidden = !VO.they;
}
$('btnMic').onclick = () => {
  if (!VO.mic) return startMic();
  stopMic(); toast('Your microphone is off', 1500);
};

// ====================================================================
// Layout: fit-to-screen + zoom + pan
// ====================================================================
// Empty space kept above and below the remote screen. The pointer in it stays on the screen's
// top / bottom edge and keeps pushing, so a hidden Dock, taskbar or menu bar comes up without
// having to hit the very last pixel.
const EDGE = 32;
function layout() {
  if (!S.cw) return;
  const sw = stage.clientWidth, sh = stage.clientHeight;
  S.fit = Math.min(sw / S.cw, Math.max(sh * 0.5, sh - 2 * EDGE) / S.ch);
  const s = S.fit * S.zoom;
  const vw = S.cw * s, vh = S.ch * s;
  // center when smaller than the stage, clamp pan otherwise (zoomed in: the edge space too)
  S.panX = vw <= sw ? (sw - vw) / 2 : Math.min(0, Math.max(sw - vw, S.panX));
  S.panY = vh <= sh - 2 * EDGE ? (sh - vh) / 2 : Math.min(EDGE, Math.max(sh - vh - EDGE, S.panY));
  view.style.width = vw + 'px'; view.style.height = vh + 'px';
  view.style.transform = `translate(${S.panX}px, ${S.panY}px)`;
  drawCursor();
}
function setZoom(z, cx, cy) {
  const old = S.fit * S.zoom;
  S.zoom = Math.max(1, Math.min(6, z));
  const s = S.fit * S.zoom;
  if (cx === undefined) { cx = stage.clientWidth / 2; cy = stage.clientHeight / 2; }
  S.panX = cx - (cx - S.panX) * s / old;
  S.panY = cy - (cy - S.panY) * s / old;
  layout();
  autoSharp();
}
// Zoomed in = you want to read small things: stream full resolution, go back when zoomed out.
let autoSharpTimer = 0;
function autoSharp() {
  clearTimeout(autoSharpTimer);
  autoSharpTimer = setTimeout(() => {
    const chosen = $('selQuality').value;
    if (S.zoom >= 1.5 && chosen !== 'quality' && !S.autoSharp) {
      S.autoSharp = true; send({ t: 'settings', preset: 'quality' }); toast('Zoomed in: full sharpness', 1500);
    } else if (S.zoom < 1.3 && S.autoSharp) {
      S.autoSharp = false; send({ t: 'settings', preset: chosen });
    }
  }, 250);
}
function drawCursor() {
  rcursor.style.display = (S.cursor.visible && !S.cursorInFrame) || isTouch ? '' : 'none';
  if (!S.cw) return;
  const s = S.fit * S.zoom;
  rcursor.style.transform = `translate(${S.cursor.x * S.cw * s - 1}px, ${S.cursor.y * S.ch * s - 1}px)`;
}
function followCursor() {
  if (S.zoom <= 1.01) return;
  const s = S.fit * S.zoom, m = 40;
  const x = S.panX + S.cursor.x * S.cw * s, y = S.panY + S.cursor.y * S.ch * s;
  const sw = stage.clientWidth, sh = stage.clientHeight;
  let moved = false;
  if (x < m) { S.panX += m - x; moved = true; } else if (x > sw - m) { S.panX -= x - (sw - m); moved = true; }
  if (y < m) { S.panY += m - y; moved = true; } else if (y > sh - m) { S.panY -= y - (sh - m); moved = true; }
  if (moved) layout();
}
addEventListener('resize', layout);

function norm(clientX, clientY) {
  const r = view.getBoundingClientRect();
  // the last pixel row/column is the screen's edge (so a hidden Dock or taskbar can be reached)
  return {
    x: Math.min(1, Math.max(0, (clientX - r.left) / Math.max(1, r.width - 1))),
    y: Math.min(1, Math.max(0, (clientY - r.top) / Math.max(1, r.height - 1))),
  };
}

// ====================================================================
// Mouse (desktop)
// ====================================================================
let pendingMove = null, moveRaf = 0;
function queueMove(p) {
  pendingMove = p;
  if (!moveRaf) moveRaf = requestAnimationFrame(() => {
    moveRaf = 0;
    if (pendingMove) { send({ t: 'mm', x: +pendingMove.x.toFixed(5), y: +pendingMove.y.toFixed(5) }); pendingMove = null; }
  });
}
function localCursor(p) {
  S.cursor.x = p.x; S.cursor.y = p.y; S.cursor.visible = true; S.localMoveAt = performance.now();
  drawCursor();
}

stage.addEventListener('pointerdown', e => {
  if (e.pointerType === 'touch') return touchDown(e);
  if (!S.connected) return;
  e.preventDefault();
  viewOnlyHint();
  stage.setPointerCapture(e.pointerId);
  const p = norm(e.clientX, e.clientY); localCursor(p);
  send({ t: 'mb', b: e.button, d: true, x: p.x, y: p.y });
});
// Pointer outside the picture (the edge space): keep pushing against that screen edge for a
// moment, like a real mouse held against it (that is what brings up a hidden Dock).
let edgeTimer = 0;
function edgeHold(clientX, clientY) {
  clearInterval(edgeTimer); edgeTimer = 0;
  const r = view.getBoundingClientRect();
  if (clientX > r.left && clientX < r.right - 1 && clientY > r.top && clientY < r.bottom - 1) return;
  const p = norm(clientX, clientY);
  let n = 0;
  edgeTimer = setInterval(() => {
    if (++n > 15 || !S.connected) { clearInterval(edgeTimer); edgeTimer = 0; return; }
    send({ t: 'mm', x: +p.x.toFixed(5), y: +p.y.toFixed(5) });
  }, 100);
}
stage.addEventListener('pointermove', e => {
  if (e.pointerType === 'touch') return touchMove(e);
  if (!S.connected) return;
  const events = e.getCoalescedEvents ? e.getCoalescedEvents() : [e];
  const last = events[events.length - 1] || e;
  const p = norm(last.clientX, last.clientY); localCursor(p); queueMove(p);
  edgeHold(last.clientX, last.clientY);
});
stage.addEventListener('pointerleave', () => { clearInterval(edgeTimer); edgeTimer = 0; });
stage.addEventListener('pointerup', e => {
  if (e.pointerType === 'touch') return touchUp(e);
  if (!S.connected) return;
  const p = norm(e.clientX, e.clientY);
  send({ t: 'mb', b: e.button, d: false, x: p.x, y: p.y });
});
stage.addEventListener('pointercancel', e => { if (e.pointerType === 'touch') touchUp(e, true); });
stage.addEventListener('contextmenu', e => e.preventDefault());

let wheelAcc = { x: 0, y: 0 };
stage.addEventListener('wheel', e => {
  e.preventDefault();
  if (!S.connected) return;
  if (e.ctrlKey && isTouch) return; // pinch-zoom gesture on trackpads
  const unit = e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? 400 : 1;
  wheelAcc.x += e.deltaX * unit; wheelAcc.y += e.deltaY * unit;
  const dy = Math.trunc(wheelAcc.y / 100), dx = Math.trunc(wheelAcc.x / 100);
  if (dy || dx) { wheelAcc.y -= dy * 100; wheelAcc.x -= dx * 100; send({ t: 'wh', dx, dy }); }
}, { passive: false });

// ====================================================================
// Keyboard (physical)
// ====================================================================
function keyEvent(e, down) {
  if (!S.connected || $('session').hidden) return;
  const tgt = e.target;
  if (tgt === $('kbInput')) return;                        // handled by the mobile keyboard logic
  if (tgt && (tgt.tagName === 'INPUT' || tgt.tagName === 'TEXTAREA' || tgt.tagName === 'SELECT')) return;
  if (e.isComposing || e.keyCode === 229) return;
  // Ctrl+V (⌘V on a Mac): let the browser fire its paste event first, so this device's clipboard is pasted
  if (down && pasteMod(e) && !e.altKey && e.code === 'KeyV' && clipSyncOn() && S.control) return startPaste();
  e.preventDefault();
  if (!e.code && !e.key) return;
  send({ t: 'k', code: swapCode(e.code || ''), key: e.key || '', d: down });
}
addEventListener('keydown', e => keyEvent(e, true));
addEventListener('keyup', e => keyEvent(e, false));
addEventListener('blur', () => send({ t: 'release' }));

// ====================================================================
// Clipboard sync: Ctrl+V pastes this device's clipboard on the remote computer;
// text copied there (Ctrl+C, right-click → Copy…) lands in this device's clipboard.
// ====================================================================
const clipSyncOn = () => localStorage.getItem('an_clipsync') !== '0';
let pendingPaste = null;   // Ctrl+V pressed, waiting for the browser's paste event
let pendingClip = null;    // remote text the browser didn't let us copy yet: { text, at }

function startPaste() {
  clearTimeout(pendingPaste);
  // Some browsers (Safari) fire no paste event outside text fields: then paste the remote clipboard.
  pendingPaste = setTimeout(() => finishPaste(null), 300);
}
function finishPaste(text) {
  if (!pendingPaste) return;
  clearTimeout(pendingPaste); pendingPaste = null;
  if (text) send({ t: 'clip_set', text: text.slice(0, 200000), quiet: true }); // set before the key press
  tapKey('KeyV'); // Ctrl is already held down on the remote computer
}
document.addEventListener('paste', e => {
  if (!pendingPaste) return; // a paste into this page's own fields
  e.preventDefault();
  finishPaste(e.clipboardData ? e.clipboardData.getData('text/plain') : null);
});

function copyWithSelection(text) {
  // works on plain http:// pages too, but only inside a click / key press
  const prev = document.activeElement;
  const ta = document.createElement('textarea');
  ta.value = text; ta.setAttribute('readonly', '');
  ta.style.cssText = 'position:fixed;top:-1000px;left:0;opacity:0';
  document.body.appendChild(ta); ta.select();
  let ok = false; try { ok = document.execCommand('copy'); } catch {}
  ta.remove();
  if (prev && prev !== document.body && prev.focus) prev.focus({ preventScroll: true });
  return ok;
}
function clipFromRemote(text) {
  $('clipText').value = text;
  pendingClip = { text, at: Date.now() };
  if (navigator.clipboard && window.isSecureContext && document.hasFocus()) {
    navigator.clipboard.writeText(text).then(() => {
      if (pendingClip && pendingClip.text === text) pendingClip = null;
      toast('Copied from the remote computer', 1500);
    }, () => toast('Copied on the remote computer · click 📋 to copy it here too', 3500));
  } else {
    toast('Copied on the remote computer · click 📋 to copy it here too', 3500);
  }
}
// The browser only allows copying during a click or key press: use the next one.
function flushPendingClip() {
  if (!pendingClip) return;
  const { text, at } = pendingClip; pendingClip = null;
  if (Date.now() - at > 60000) return; // too old: don't overwrite something copied here since
  if (copyWithSelection(text)) toast('Copied from the remote computer', 1500);
}
addEventListener('pointerdown', flushPendingClip, true);
addEventListener('keydown', e => { if (!(pasteMod(e) && e.code === 'KeyV')) flushPendingClip(); }, true);

// ====================================================================
// Touch: trackpad mode / direct mode, 2-finger scroll + pinch zoom
// ====================================================================
const T = { pts: new Map(), mode: null, start: 0, moved: false, longTimer: 0, longFired: false,
  lastTapEnd: 0, dragging: false, two: null, scrollAcc: 0, maxPts: 0 };

function touchMode() { return $('selMode').value; }
function clickAt(b) {
  const c = S.cursor;
  send({ t: 'mb', b, d: true, x: c.x, y: c.y });
  send({ t: 'mb', b, d: false, x: c.x, y: c.y });
}
function moveCursorTo(p) { localCursor(p); queueMove(p); followCursor(); }

function touchDown(e) {
  if (!S.connected) return;
  e.preventDefault();
  viewOnlyHint();
  stage.setPointerCapture(e.pointerId);
  T.pts.set(e.pointerId, { x: e.clientX, y: e.clientY, sx: e.clientX, sy: e.clientY });
  T.maxPts = Math.max(T.maxPts, T.pts.size);
  clearTimeout(T.longTimer);
  if (T.pts.size === 1) {
    T.start = performance.now(); T.moved = false; T.longFired = false; T.dragging = false;
    if (touchMode() === 'direct') {
      moveCursorTo(norm(e.clientX, e.clientY));
    } else if (T.start - T.lastTapEnd < 280) {
      // tap, then touch again and drag = hold left button
      T.dragging = true;
      send({ t: 'mb', b: 0, d: true, x: S.cursor.x, y: S.cursor.y });
    }
    T.longTimer = setTimeout(() => {
      if (!T.moved && T.pts.size === 1 && !T.dragging) {
        T.longFired = true;
        if (navigator.vibrate) navigator.vibrate(20);
        clickAt(2);
      }
    }, 550);
  } else if (T.pts.size === 2) {
    if (T.dragging) { send({ t: 'mb', b: 0, d: false, x: S.cursor.x, y: S.cursor.y }); T.dragging = false; }
    const [a, b] = [...T.pts.values()];
    T.two = { d0: Math.hypot(a.x - b.x, a.y - b.y), mx: (a.x + b.x) / 2, my: (a.y + b.y) / 2, zoom0: S.zoom, kind: null, t: performance.now() };
    T.scrollAcc = 0;
  }
}

function touchMove(e) {
  const p = T.pts.get(e.pointerId);
  if (!p || !S.connected) return;
  e.preventDefault();
  const dx = e.clientX - p.x, dy = e.clientY - p.y;
  p.x = e.clientX; p.y = e.clientY;
  if (Math.hypot(p.x - p.sx, p.y - p.sy) > 9) T.moved = true;

  if (T.pts.size === 1 && T.maxPts === 1) {
    if (touchMode() === 'direct') {
      if (T.moved && !T.dragging && !T.longFired && !S.rightNext) {
        T.dragging = true;
        const s = norm(p.sx, p.sy);
        send({ t: 'mb', b: 0, d: true, x: s.x, y: s.y });
      }
      moveCursorTo(norm(p.x, p.y));
    } else {
      // trackpad: relative movement with a little acceleration
      const r = view.getBoundingClientRect();
      const speed = Math.hypot(dx, dy);
      const accel = 1.2 + Math.min(2.2, speed / 12);
      moveCursorTo({
        x: Math.min(1, Math.max(0, S.cursor.x + dx * accel / r.width)),
        y: Math.min(1, Math.max(0, S.cursor.y + dy * accel / r.height)),
      });
    }
  } else if (T.pts.size === 2 && T.two) {
    const [a, b] = [...T.pts.values()];
    const d = Math.hypot(a.x - b.x, a.y - b.y);
    const mx = (a.x + b.x) / 2, my = (a.y + b.y) / 2;
    const tw = T.two;
    if (!tw.kind) {
      if (Math.abs(d / tw.d0 - 1) > 0.12) tw.kind = 'pinch';
      else if (Math.hypot(mx - tw.mx, my - tw.my) > 10) tw.kind = 'scroll';
    }
    if (tw.kind === 'pinch') {
      const sr = stage.getBoundingClientRect();
      S.panX += mx - tw.mx; S.panY += my - tw.my;
      setZoom(tw.zoom0 * d / tw.d0, mx - sr.left, my - sr.top);
    } else if (tw.kind === 'scroll') {
      T.scrollAcc += (my - tw.my);
      const steps = Math.trunc(T.scrollAcc / 28);
      if (steps) { T.scrollAcc -= steps * 28; send({ t: 'wh', dx: 0, dy: -steps }); }
    }
    tw.mx = mx; tw.my = my;
  }
}

function touchUp(e, cancelled) {
  if (!T.pts.has(e.pointerId)) return;
  T.pts.delete(e.pointerId);
  clearTimeout(T.longTimer);
  const now = performance.now();
  if (T.pts.size === 0) {
    const short = now - T.start < 260;
    if (!cancelled && T.maxPts === 2 && T.two && !T.two.kind && now - T.two.t < 350) {
      clickAt(2); // two-finger tap = right click
    } else if (!cancelled && T.maxPts >= 3 && !T.moved) {
      toggleKeyboard();
    } else if (T.dragging) {
      send({ t: 'mb', b: 0, d: false, x: S.cursor.x, y: S.cursor.y });
    } else if (!cancelled && T.maxPts === 1 && !T.moved && !T.longFired && (short || S.rightNext)) {
      if (S.rightNext) { clickAt(2); setRightNext(false); }
      else { clickAt(0); T.lastTapEnd = now; }
    }
    T.dragging = false; T.two = null; T.maxPts = 0;
  } else if (T.pts.size === 1) {
    T.two = null;
  }
}

// ====================================================================
// On-screen keyboard (phones) — diffs the hidden textarea so it works
// with autocorrect, swipe typing and IMEs.
// ====================================================================
const kb = $('kbInput');
const SENT = '          ';
let kbPrev = SENT, composing = false;
function resetKb() { kb.value = SENT; kbPrev = SENT; try { kb.setSelectionRange(SENT.length, SENT.length); } catch {} }
function tapKey(code) { send({ t: 'k', code, key: '', d: true }); send({ t: 'k', code, key: '', d: false }); }
function sendTyped(text) {
  if (!text) return;
  if (S.sticky.size) {
    // with Ctrl/Alt/Win held, send real keys so shortcuts work
    for (const ch of text) {
      const c = /[a-z]/i.test(ch) ? 'Key' + ch.toUpperCase() : /\d/.test(ch) ? 'Digit' + ch : null;
      if (c) tapKey(c); else send({ t: 'text', s: ch });
    }
    releaseSticky();
    return;
  }
  const parts = text.split('\n');
  parts.forEach((part, i) => {
    if (part) send({ t: 'text', s: part });
    if (i < parts.length - 1) tapKey('Enter');
  });
}
kb.addEventListener('compositionstart', () => composing = true);
kb.addEventListener('compositionend', () => { composing = false; setTimeout(() => { if (!composing && (kb.value.length > 60 || kb.value.length < 4)) resetKb(); }, 0); });
kb.addEventListener('input', () => {
  const cur = kb.value;
  let p = 0; const max = Math.min(cur.length, kbPrev.length);
  while (p < max && cur[p] === kbPrev[p]) p++;
  const deleted = kbPrev.length - p, added = cur.slice(p);
  for (let i = 0; i < deleted; i++) tapKey('Backspace');
  sendTyped(added);
  kbPrev = cur;
  if (!composing && (cur.length > 60 || cur.length < 4)) resetKb();
});
kb.addEventListener('keydown', e => {
  // keys that produce no text in a textarea
  const map = { ArrowLeft: 1, ArrowRight: 1, ArrowUp: 1, ArrowDown: 1, Escape: 1, Tab: 1, Delete: 1, Home: 1, End: 1 };
  if (map[e.key]) { e.preventDefault(); tapKey(e.key); }
  if (e.key === 'Backspace' && kb.value === kbPrev && kb.selectionStart === 0) { e.preventDefault(); tapKey('Backspace'); }
});
function toggleKeyboard() {
  const open = $('keybar').hidden;
  $('keybar').hidden = !open;
  $('btnKeyboard').classList.toggle('on', open);
  if (open) { resetKb(); kb.focus(); } else { kb.blur(); releaseSticky(); }
}
$('btnKeyboard').onclick = toggleKeyboard;

// special keys bar
function releaseSticky() {
  for (const code of S.sticky) send({ t: 'k', code, key: '', d: false });
  S.sticky.clear();
  document.querySelectorAll('#keybar [data-mod]').forEach(b => b.classList.remove('on'));
}
$('keybar').addEventListener('pointerdown', e => e.preventDefault()); // keep the phone keyboard open
$('keybar').addEventListener('click', e => {
  const b = e.target.closest('button'); if (!b) return;
  if (b.dataset.mod) {
    const code = b.dataset.mod;
    if (S.sticky.has(code)) { S.sticky.delete(code); send({ t: 'k', code, key: '', d: false }); b.classList.remove('on'); }
    else { S.sticky.add(code); send({ t: 'k', code, key: '', d: true }); b.classList.add('on'); }
  } else if (b.dataset.key) {
    tapKey(b.dataset.key);
    releaseSticky();
  }
  if (!$('keybar').hidden) kb.focus();
});

// ====================================================================
// Keys for the remote computer's system: Mac shortcuts for a Mac, Windows ones for Windows…
// ====================================================================
const viewerMac = /Mac|iPhone|iPad|iPod/.test(navigator.platform || navigator.userAgent || '');
const remoteMac = () => S.os === 'macOS';
// Between a Mac and a PC, the key you copy / paste with is swapped: Ctrl on the PC acts as ⌘ on the
// Mac (and ⌘ on a Mac as Ctrl on the PC), so the usual shortcuts just work. Can be switched off.
const swapOn = () => viewerMac !== remoteMac() && localStorage.getItem('an_swapmods') !== '0';
const SWAP = { ControlLeft: 'MetaLeft', ControlRight: 'MetaRight', MetaLeft: 'ControlLeft', MetaRight: 'ControlRight' };
function swapCode(code) { return swapOn() && SWAP[code] ? SWAP[code] : code; }
// the key this device copies / pastes with
const pasteMod = e => viewerMac ? e.metaKey : e.ctrlKey;

const COMBOS = {
  macOS: [
    ['MetaLeft,Tab', 'Switch apps (⌘ Tab)'],
    ['MetaLeft,Space', 'Spotlight search (⌘ Space)'],
    ['ControlLeft,ArrowUp', 'Mission Control (⌃ ↑)'],
    ['ControlLeft,ArrowDown', 'App windows (⌃ ↓)'],
    ['MetaLeft,AltLeft,KeyD', 'Show / hide Dock (⌘ ⌥ D)'],
    ['MetaLeft,AltLeft,Escape', 'Force Quit (⌘ ⌥ Esc)'],
    ['MetaLeft,KeyQ', 'Quit app (⌘ Q)'],
    ['MetaLeft,KeyW', 'Close window (⌘ W)'],
    ['MetaLeft,KeyC', 'Copy (⌘ C)'],
    ['MetaLeft,KeyV', 'Paste (⌘ V)'],
    ['MetaLeft,KeyX', 'Cut (⌘ X)'],
    ['MetaLeft,KeyZ', 'Undo (⌘ Z)'],
    ['MetaLeft,KeyA', 'Select all (⌘ A)'],
    ['MetaLeft,KeyS', 'Save (⌘ S)'],
    ['MetaLeft,ShiftLeft,Digit3', 'Screenshot (⌘ ⇧ 3)'],
    ['MetaLeft,ShiftLeft,Digit4', 'Screenshot of an area (⌘ ⇧ 4)'],
    ['ControlLeft,MetaLeft,KeyQ', 'Lock screen (⌃ ⌘ Q)'],
  ],
  Windows: [
    ['AltLeft,Tab', 'Alt + Tab'],
    ['MetaLeft', 'Start'],
    ['MetaLeft,KeyD', 'Show desktop (Win + D)'],
    ['MetaLeft,KeyR', 'Run (Win + R)'],
    ['MetaLeft,KeyE', 'Files (Win + E)'],
    ['ControlLeft,ShiftLeft,Escape', 'Task Manager'],
    ['AltLeft,F4', 'Close window (Alt + F4)'],
    ['ControlLeft,KeyC', 'Copy (Ctrl + C)'],
    ['ControlLeft,KeyV', 'Paste (Ctrl + V)'],
    ['ControlLeft,KeyX', 'Cut (Ctrl + X)'],
    ['ControlLeft,KeyZ', 'Undo (Ctrl + Z)'],
    ['ControlLeft,KeyA', 'Select all (Ctrl + A)'],
    ['ControlLeft,KeyS', 'Save (Ctrl + S)'],
    ['MetaLeft,ShiftLeft,KeyS', 'Screenshot of an area (Win + Shift + S)'],
    ['MetaLeft,KeyL', 'Lock (Win + L)'],
    ['PrintScreen', 'Print Screen'],
  ],
  Linux: [
    ['AltLeft,Tab', 'Alt + Tab'],
    ['MetaLeft', 'Activities / Super'],
    ['ControlLeft,AltLeft,KeyT', 'Terminal (Ctrl + Alt + T)'],
    ['AltLeft,F4', 'Close window (Alt + F4)'],
    ['ControlLeft,KeyC', 'Copy (Ctrl + C)'],
    ['ControlLeft,KeyV', 'Paste (Ctrl + V)'],
    ['ControlLeft,KeyX', 'Cut (Ctrl + X)'],
    ['ControlLeft,KeyZ', 'Undo (Ctrl + Z)'],
    ['ControlLeft,KeyA', 'Select all (Ctrl + A)'],
    ['ControlLeft,KeyS', 'Save (Ctrl + S)'],
    ['MetaLeft,KeyL', 'Lock (Super + L)'],
    ['PrintScreen', 'Screenshot (Print Screen)'],
  ],
};
function setupKeysForOs() {
  const mac = remoteMac(), os = COMBOS[S.os] ? S.os : 'Windows';
  const box = $('combos'); box.innerHTML = '';
  for (const [codes, label] of COMBOS[os]) {
    const b = document.createElement('button'); b.dataset.combo = codes; b.textContent = label; box.appendChild(b);
  }
  // on-screen modifier keys (phones / tablets)
  $('kbCtrl').textContent = mac ? '⌃ Control' : 'Ctrl';
  $('kbAlt').textContent = mac ? '⌥ Option' : 'Alt';
  $('kbMeta').textContent = mac ? '⌘ Cmd' : os === 'Linux' ? 'Super' : 'Win';
  // Mac: ⌘ is the key used most, so put it first
  if (mac) $('kbMeta').parentNode.prepend($('kbMeta')); else $('kbAlt').after($('kbMeta'));
  document.querySelectorAll('.modNames').forEach(el => el.textContent = mac ? '⌘ Cmd, ⌃ Control, ⌥ Option, Shift' : os === 'Linux' ? 'Ctrl, Alt, Shift, Super' : 'Ctrl, Alt, Shift, Win');
  $('helpFull').textContent = mac ? '⌘ Tab, ⌘ Space and Esc' : 'Alt+Tab, Win key and Esc';
  $('helpKeys').textContent = mac ? '⌘ Tab, Spotlight, Mission Control, Force Quit, ⌘ C / V' : os === 'Linux' ? 'Alt+Tab, Super, Terminal, Ctrl+C / V' : 'Alt+Tab, Task Manager, Win+D, Ctrl+C / V';
  $('btnKeys').title = mac ? 'Mac shortcuts: ⌘ Tab, Spotlight, Force Quit, F-keys…' : 'Shortcuts: Alt+Tab, Ctrl+C, F-keys…';
  // Ctrl <-> ⌘ swap between a Mac and a PC
  const mixed = viewerMac !== mac;
  $('swapRow').hidden = !mixed || isTouch;
  $('swapMods').checked = swapOn();
  $('swapLabel').textContent = viewerMac ? 'Use ⌘ as Ctrl (⌘C / ⌘V copy and paste there)' : 'Use Ctrl as ⌘ (Ctrl+C / Ctrl+V copy and paste on the Mac)';
  $('clipKeys').textContent = viewerMac ? '⌘C / ⌘V' : 'Ctrl+C / Ctrl+V';
}
$('swapMods').onchange = e => {
  send({ t: 'release' });
  localStorage.setItem('an_swapmods', e.target.checked ? '1' : '0');
  toast(e.target.checked ? 'Copy / paste keys matched to the other computer' : 'Keys sent exactly as pressed', 2000);
};

// combos menu
const fk = document.querySelector('.fkeys');
for (let i = 1; i <= 12; i++) { const b = document.createElement('button'); b.textContent = 'F' + i; b.dataset.combo = 'F' + i; fk.appendChild(b); }
$('btnKeys').onclick = () => { $('keysMenu').hidden = !$('keysMenu').hidden; };
$('keysMenu').addEventListener('click', e => {
  const b = e.target.closest('button[data-combo]'); if (!b) return;
  send({ t: 'combo', codes: b.dataset.combo.split(',') });
  $('keysMenu').hidden = true;
  toast(b.textContent.trim(), 1200);
});

// ====================================================================
// Toolbar
// ====================================================================
$('btnClose').onclick = () => leaveSession();
$('tbToggle').onclick = () => $('toolbar').classList.toggle('collapsed');
$('selMonitor').onchange = e => { S.monitor = +e.target.value; send({ t: 'settings', monitor: S.monitor }); };
$('selQuality').onchange = e => {
  localStorage.setItem('an_q', e.target.value); S.autoSharp = false;
  send({ t: 'settings', preset: e.target.value });
  toast({ speed: 'Fast: smoother on slow connections', balanced: 'HD: sharp and smooth', quality: 'Sharp: full resolution, best for small text' }[e.target.value]);
};
$('selMode').onchange = e => {
  localStorage.setItem('an_touch', e.target.value);
  toast(e.target.value === 'direct' ? 'Tap to click: tap exactly where you want to click' : 'Trackpad: drag to move the pointer, tap to click');
};
$('btnRight').onclick = () => { setRightNext(!S.rightNext); if (S.rightNext) toast('Now tap where you want to right-click', 2000); };
$('btnHelp').onclick = () => { $('helpDlg').hidden = !$('helpDlg').hidden; };
$('helpClose').onclick = () => { $('helpDlg').hidden = true; };
$('btnZoomIn').onclick = () => setZoom(S.zoom * 1.5);
$('btnZoomOut').onclick = () => setZoom(S.zoom / 1.5);
$('btnFull').onclick = async () => {
  try {
    if (document.fullscreenElement) await document.exitFullscreen();
    else {
      await document.documentElement.requestFullscreen({ navigationUI: 'hide' });
      // capture Alt+Tab, Win, Esc… where the browser allows it
      if (navigator.keyboard && navigator.keyboard.lock) navigator.keyboard.lock().catch(() => {});
    }
  } catch { toast('Full screen is not available here'); }
};
document.addEventListener('fullscreenchange', () => setTimeout(layout, 50));
$('btnClip').onclick = () => { $('clipDlg').hidden = !$('clipDlg').hidden; };
$('clipSync').checked = clipSyncOn();
$('clipSync').onchange = e => {
  localStorage.setItem('an_clipsync', e.target.checked ? '1' : '0');
  send({ t: 'clip_sync', on: e.target.checked });
  toast(e.target.checked ? 'Clipboard sync ON: Ctrl+C / Ctrl+V work between the two devices' : 'Clipboard sync OFF');
};
$('clipClose').onclick = () => $('clipDlg').hidden = true;
$('clipSend').onclick = () => { send({ t: 'clip_set', text: $('clipText').value }); };
$('clipType').onclick = () => { sendTyped($('clipText').value); $('clipDlg').hidden = true; };
$('clipGet').onclick = () => send({ t: 'clip_get' });
stage.addEventListener('pointerdown', () => { $('keysMenu').hidden = true; }, true);

// stats + keep-alive
setInterval(() => {
  if (!S.connected) return;
  send({ t: 'ping', ts: performance.now() });
  const st = S.stats;
  $('stats').textContent = `${S.cw}×${S.ch} · ${st.frames} fps · ${Math.round(st.bytes / 1024)} KB/s · ${st.rtt} ms`;
  st.frames = 0; st.bytes = 0;
}, 1000);

// ====================================================================
// Start
// ====================================================================
$('server').value = store.server;
const qid = new URLSearchParams(location.search).get('id');
if (qid) $('devId').value = prettyId(qid);
renderRecent();
if (qid) {
  const saved = store.recent.find(r => r.id === cleanId(qid) && r.key);
  if (saved) connect(saved.id, '', saved); else $('devPw').focus();
} else {
  $('devId').focus();
}
}
