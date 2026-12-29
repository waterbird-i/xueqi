import { STYLES, drawFolderIcon, renderIconSet } from './folderArt.js';
import { words, formatInterval, formatCountdown, formatResumeTime, restoreMessage, weatherStatus } from './labels.mjs';
import { compendium } from './book.js';
import { post, receive } from './bridge.js';
import { createEffortSettings } from './effort.js';

const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const waiting = new Map();
let request = 0;
function folders(op, data = {}) {
  return new Promise((resolve, reject) => {
    const ticket = ++request;
    waiting.set(ticket, { resolve, reject });
    post({ kind: 'folders', ticket, op, ...data });
  });
}
const api = {
  set: (key, value) => post({ kind: 'set', key, value }),
  action: (name, arg) => post({ kind: 'action', name, arg }),
  hide: () => post({ kind: 'hide' }),
  quit: () => post({ kind: 'quit' }),
  folders: {
    list: () => folders('list'),
    apply: data => folders('apply', data),
    restore: path => folders('restore', { path }),
    forgetMissing: (path, forgetKey) => folders('forgetMissing', { path, forgetKey }),
    restoreAll: () => folders('restoreAll'),
  },
};
const book = compendium();
let settings = {};
let runtime = {};
let stats = null;
let styleId = STYLES[0].id;
let PLOW_STEPS;
let shown = false;
const modelAppearance = $('#modelAppearance');
let appearanceTicket = 0;
const effortSettings = createEffortSettings($('.effort-panel', modelAppearance), $('#effortStyleName'), value => {
  post({kind:'appearance', ticket:++appearanceTicket, value});
});
function showEffortPreview() {
  effortSettings.show(shown && modelAppearance.open && $('[data-view=settings]').classList.contains('on'));
}
modelAppearance.addEventListener('toggle', () => {
  showEffortPreview();
  if (modelAppearance.open) modelAppearance.scrollIntoView({block:'nearest'});
});

function paintSky(canvas, dots) {
  const w = canvas.clientWidth, h = canvas.clientHeight, ratio = window.devicePixelRatio || 1;
  if (!w || !h) return;
  const width = Math.round(w * ratio), height = Math.round(h * ratio);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const g = canvas.getContext('2d');
  g.setTransform(ratio, 0, 0, ratio, 0, 0);
  g.clearRect(0, 0, w, h);
  g.fillStyle = '#fff';
  for (const [x, y, r, a] of dots) {
    g.globalAlpha = a;
    g.beginPath();
    g.arc(x * w, y * h, r, 0, Math.PI * 2);
    g.fill();
  }
}

// ------------------------------------------------------------------ tabs
const tabs = $$('#tabs button');
const views = $$('.view');
function rememberPosition() {
  if (!shown || !document.body.classList.contains('mac')) return;
  post({ kind: 'position', tab: tabs.findIndex(b => b.classList.contains('on')),
    scroll: views.map(v => v.scrollTop), action: $('#actions .on')?.dataset.action || '',
    tip: $('#tip').open, snooze: !$('#snooze-sheet').inert });
}
for (const view of views) view.addEventListener('scroll', rememberPosition, { passive: true });
document.addEventListener('click', rememberPosition);
function moveInk() {
  const on = $('#tabs button.on');
  const ink = $('#ink');
  ink.style.width = on.offsetWidth + 'px';
  ink.style.transform = `translateX(${on.offsetLeft - 3}px)`;
}
function selectTab(idx) {
  const b = tabs[idx];
  const cur = tabs.findIndex((x) => x.classList.contains('on'));
  tabs.forEach((x) => setSelected(x, x === b));
  views.forEach((v, i) => {
    v.classList.toggle('on', i === idx);
    v.inert = i !== idx;
    v.classList.toggle('left', i < idx);
  });
  if (cur !== idx) moveInk();
  book.show(b.dataset.tab === 'book');
  showEffortPreview();
  publishDropZone();
}
tabs.forEach((b, idx) => b.addEventListener('click', () => {
  selectTab(idx);
  if (b.dataset.tab === 'folders') refreshFolders();
}));
requestAnimationFrame(moveInk);
$('#open-book').addEventListener('click', () => {
  $('[data-tab=book]').click();
  $('.characters .on').focus();
});

// ------------------------------------------------------------------ labels
function setSelected(button, selected) {
  button.classList.toggle('on', selected);
  button.setAttribute('aria-pressed', String(selected));
}

function showSnooze(open) {
  const sheet = $('#snooze-sheet');
  sheet.classList.toggle('open', open);
  sheet.inert = !open;
  $('[data-act=snooze]').setAttribute('aria-expanded', String(open));
}

function setRangeLabel(input, key, text) {
  $('#lv-' + key).textContent = text;
  input.setAttribute('aria-valuetext', text);
}

function paintRange(r) {
  const p = ((r.value - r.min) / (r.max - r.min)) * 100;
  r.style.setProperty('--p', p + '%');
}

// ------------------------------------------------------------------ bind settings
function render() {
  $('#enabled').checked = !!settings.enabled;
  $('#throw').disabled = !settings.dodo;
  settings.dodoCharacter = settings.dodoCharacter === 'bird' ? 'bird' : 'dodo';
  book.render(settings.dodoCharacter, settings.dodo);
  $('#play-tip').textContent = settings.cursorInteraction
    ? '慢划积雪滚雪球，快划扫雪。拖动三颗雪球叠成雪人。'
    : '在「设置」里打开「用鼠标拨雪」，就能滚雪球、堆雪人。';
  $$('input[type=range][data-set]').forEach((r) => {
    const k = r.dataset.set;
    if (document.activeElement !== r) r.value = settings[k];
    paintRange(r);
    setRangeLabel(r, k, words[k](+r.value));
  });
  const pi = $('#plow-interval');
  let idx = PLOW_STEPS.indexOf(settings.plowIntervalMin);
  if (idx < 0) idx = 3;
  if (document.activeElement !== pi) pi.value = idx;
  paintRange(pi);
  setRangeLabel(pi, 'plow', formatInterval(PLOW_STEPS[+pi.value]));
  $$('input[type=checkbox][data-set]').forEach((c) => { c.checked = !!settings[c.dataset.set]; });
  $$('.seg[data-seg]').forEach((seg) => {
    const k = seg.dataset.seg;
    $$('button', seg).forEach((b) => setSelected(b, String(settings[k]) === b.dataset.v));
  });
  $('#q-hint').textContent = { high: '跟随屏幕刷新率', balanced: '每秒 60 帧', battery: '每秒 30 帧，雪花较少' }[settings.quality] || '';
  // snooze
  const snoozing = runtime.snoozedUntil > Date.now();
  const sheet = $('#snooze-sheet');
  sheet.classList.toggle('snoozing', snoozing);
  if (snoozing) {
    showSnooze(true);
  } else {
    $('#snooze-title').textContent = '暂停降雪多久？';
  }
  $('[data-act=snooze]').classList.toggle('snoozed', snoozing);
  $('#snooze-sub').textContent = snoozing ? '暂停中…' : '选择暂停时长';
  if (stats) renderStats();
  else renderStatus();
}

function renderStatus() {
  const s = $('#status');
  let text;
  if (!settings.enabled) text = '降雪已关闭';
  else if (runtime.snoozedUntil > Date.now()) text = '降雪已暂停';
  else {
    text = weatherStatus(stats?.flakes || 0, (stats?.maxDepth || 0) / 10);
  }
  if (s.textContent !== text) s.textContent = text;
  // 面板跨夜保持打开时，「明天」也要及时变为「今天」。
  if (runtime.snoozedUntil > Date.now()) {
    const title = $('#snooze-title');
    const resume = formatResumeTime(runtime.snoozedUntil);
    if (title.textContent !== resume) title.textContent = resume;
  }
}

function renderStats() {
  if (!stats) return;
  // 雪景暂停后不再发送统计数据，避免一直显示暂停前的雪花数。
  const active = settings.enabled && !(runtime.snoozedUntil > Date.now());
  const depth = (active ? stats.maxDepth / 10 : 0).toFixed(1);
  $('#st-depth').innerHTML = `${depth}<small> 厘米</small>`;
  $('#st-flakes').textContent = active ? stats.flakes.toLocaleString('zh-CN') : '0';
  const next = runtime.nextPlowAt - Date.now();
  let p = '—';
  if (active && stats.plows > 0) p = '清雪中';
  else if (active && next > 0) {
    p = formatCountdown(next);
  }
  $('#st-plow').textContent = p;
  renderStatus();
}

// inputs
let restoringTip = false;
$('#tip').addEventListener('toggle', ({ currentTarget }) => {
  if (currentTarget.open && !restoringTip) currentTarget.scrollIntoView({ block: 'nearest' });
  restoringTip = false;
  rememberPosition();
});
$('#enabled').addEventListener('change', (e) => { settings.enabled = e.target.checked; api.set('enabled', e.target.checked); render(); });
$$('input[type=range][data-set]').forEach((r) => {
  r.addEventListener('input', () => {
    paintRange(r);
    settings[r.dataset.set] = +r.value;
    setRangeLabel(r, r.dataset.set, words[r.dataset.set](+r.value));
    api.set(r.dataset.set, +r.value);
  });
});
$('#plow-interval').addEventListener('input', (e) => {
  paintRange(e.target);
  const m = PLOW_STEPS[+e.target.value];
  setRangeLabel(e.target, 'plow', formatInterval(m));
  settings.plowIntervalMin = m;
  api.set('plowIntervalMin', m);
});
$$('input[type=checkbox][data-set]').forEach((c) => c.addEventListener('change', () => {
  settings[c.dataset.set] = c.checked;
  api.set(c.dataset.set, c.checked);
  render();
}));
$$('.seg[data-seg]').forEach((seg) => $$('button', seg).forEach((b) => b.addEventListener('click', () => {
  const k = seg.dataset.seg;
  const v = k === 'idleThresholdMin' ? +b.dataset.v : b.dataset.v;
  settings[k] = v;
  api.set(k, v);
  render();
})));

// actions
function pulse(el) { el.classList.remove('pulse'); void el.offsetWidth; el.classList.add('pulse'); }
$$('[data-act]').forEach((b) => b.addEventListener('click', () => {
  const act = b.dataset.act;
  pulse(b);
  if (act === 'snooze') {
    showSnooze($('#snooze-sheet').inert);
    return;
  }
  if (act === 'bury') { toast('暴风雪来啦！ ❄️'); }
  if (act === 'plow') toast('铲雪车出发了 🚜');
  if (act === 'clear') toast('积雪正在融化 ✨');
  api.action(act);
}));
$$('#snooze-opts button').forEach((b) => b.addEventListener('click', () => {
  api.action('snooze', b.dataset.min === 'tomorrow' ? 'tomorrow' : +b.dataset.min);
  toast(b.dataset.min === 'tomorrow' ? '明早 8 点再见 🌙' : `暂停降雪 ${b.textContent} 🌙`);
}));
$('#wake').addEventListener('click', () => { api.action('wake'); showSnooze(false); toast('已结束暂停 ❄️'); });
$('#quit').addEventListener('click', () => api.quit());

let update = { phase: 'idle' };
function renderUpdate(next) {
  const before = update.phase;
  update = next || update;
  const b = $('#update');
  b.textContent = {
    checking: '正在检查…',
    downloading: `正在下载 v${update.version} · ${update.progress || 0}%`,
    ready: `重启并更新到 v${update.version}`,
    manual: update.version ? `下载 v${update.version}…` : '前往下载页…',
    error: '重新检查更新',
  }[update.phase] || '检查更新';
  b.disabled = update.phase === 'checking' || update.phase === 'downloading';
  b.classList.toggle('hot', update.phase === 'ready' || update.phase === 'manual');
  if (before === update.phase) return;
  if (update.phase === 'latest') toast('已是最新版本 ✨');
  if (update.phase === 'error') toast('检查更新失败，请稍后重试');
  if (update.phase === 'ready') toast(`v${update.version} 已下载，重启即可更新`);
}
$('#update').addEventListener('click', () => {
  api.action({ ready: 'update-install', manual: 'update-page' }[update.phase] || 'update-check');
});

let toastT = 0;
function toast(msg) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.add('show');
  clearTimeout(toastT);
  toastT = setTimeout(() => t.classList.remove('show'), 2200);
}

// ------------------------------------------------------------------ folders
function iconCanvas(id, cssSize) {
  const c = document.createElement('canvas');
  const px = Math.round(cssSize * (window.devicePixelRatio || 2));
  c.width = c.height = px;
  drawFolderIcon(c.getContext('2d'), px, id);
  return c;
}

function buildStyles() {
  const wrap = $('#styles');
  wrap.innerHTML = '';
  for (const s of STYLES) {
    const b = document.createElement('button');
    b.className = 'style';
    setSelected(b, s.id === styleId);
    b.appendChild(iconCanvas(s.id, 62));
    const label = document.createElement('span');
    label.textContent = s.name;
    b.appendChild(label);
    b.addEventListener('click', () => {
      styleId = s.id;
      post({kind:'style', styleId});
      $$('.style').forEach((x) => setSelected(x, x === b));
    });
    wrap.appendChild(b);
  }
}

async function refreshFolders() {
  let items;
  try {
    items = await api.folders.list();
  } catch {
    toast('无法读取文件夹列表，请稍后重试。');
    return;
  }
  const ul = $('#folder-list');
  ul.innerHTML = '';
  $('#restore-all').style.visibility = items.length ? 'visible' : 'hidden';
  if (!items.length) {
    const li = document.createElement('li');
    li.className = 'empty';
    li.textContent = '还没有更换过文件夹图标。';
    ul.appendChild(li);
    return;
  }
  items.sort((a, b) => b.appliedAt - a.appliedAt);
  for (const it of items) {
    const li = document.createElement('li');
    li.appendChild(iconCanvas(it.styleId, 32));
    const meta = document.createElement('div');
    meta.className = 'meta';
    const b = document.createElement('b');
    b.textContent = it.pending ? it.name + ' · 待恢复' : it.name;
    const sm = document.createElement('small');
    // LRM marks keep the slashes in place while the rtl trick ellipsizes from the left
    sm.textContent = it.exists ? '\u200E' + it.path + '\u200E' : '移回原处或重新连接后可重试';
    meta.append(b, sm);
    const btn = document.createElement('button');
    btn.className = 'restore';
    const action = it.exists ? '还原' : '移除记录';
    btn.innerHTML = '<svg aria-hidden="true"><use href="#i-undo"/></svg>' + action;
    btn.setAttribute('aria-label', it.exists ? `还原“${it.name}”的图标` : `移除“${it.name}”的记录`);
    btn.addEventListener('click', async () => {
      li.classList.add('gone');
      try {
        const r = it.exists ? await api.folders.restore(it.path) :
          await api.folders.forgetMissing(it.path, it.forgetKey);
        if (!r.ok) toast(action + '失败：' + r.error);
        else if (!it.exists) toast('已移除记录，未更改文件夹图标。');
      } catch {
        toast(action + '失败，请稍后重试。');
      }
      setTimeout(refreshFolders, 300);
    });
    li.append(meta, btn);
    ul.appendChild(li);
  }
}

async function decorate(grant) {
  if (!grant) return;
  const drop = $('#drop');
  drop.classList.add('busy');
  try {
    const images = renderIconSet(styleId);
    const res = await api.folders.apply({ grant, styleId, images });
    const ok = res.filter((r) => r.ok).length;
    const bad = res.filter((r) => !r.ok);
    if (ok) toast(`已更换 ${ok} 个文件夹的图标 🎄`);
    if (bad.length) setTimeout(() => toast(`已跳过 ${bad.length} 项：${bad[0].error}`), ok ? 2300 : 0);
  } catch {
    post({ kind:'discardGrant', grant });
    toast('无法更换图标，请稍后重试。');
  } finally {
    drop.classList.remove('busy');
    refreshFolders();
  }
}

const drop = $('#drop');
['dragenter', 'dragover'].forEach((ev) => drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.add('over'); }));
['dragleave', 'dragend'].forEach((ev) => drop.addEventListener(ev, () => drop.classList.remove('over')));
window.addEventListener('dragover', e => e.preventDefault());
window.addEventListener('drop', e => e.preventDefault());
$('#choose').addEventListener('click', () => post({ kind: 'choose' }));
const folderView = $('[data-view=folders]');
function publishDropZone() {
  const active = shown && folderView.classList.contains('on');
  const r = drop.getBoundingClientRect();
  const clip = folderView.getBoundingClientRect();
  const x = Math.max(r.left, clip.left, 0);
  const y = Math.max(r.top, clip.top, 0);
  const w = Math.min(r.right, clip.right, window.innerWidth) - x;
  const h = Math.min(r.bottom, clip.bottom, window.innerHeight) - y;
  post({ kind: 'dropZone', active, rect: active && w > 0 && h > 0 ? { x, y, w, h } : null });
}
folderView.addEventListener('scroll', publishDropZone, { passive: true });
window.addEventListener('resize', publishDropZone);
for (const type of ['transitionend', 'animationend']) {
  folderView.addEventListener(type, e => {
    if (e.target === folderView || e.target === drop) publishDropZone();
  });
}
function dragAt(packet) {
  const inside = shown && folderView.classList.contains('on') &&
    drop.contains(document.elementFromPoint(packet.x, packet.y));
  drop.classList.toggle('over', packet.kind === 'hover' && inside);
  if (packet.kind === 'drop' && packet.grant) {
    if (inside) decorate(packet.grant);
    else post({ kind:'discardGrant', grant:packet.grant });
  }
}
$('#restore-all').addEventListener('click', async () => {
  $$('#folder-list li').forEach((li) => li.classList.add('gone'));
  try {
    const results = await api.folders.restoreAll();
    toast(restoreMessage(results));
  } catch {
    toast('无法全部还原，请稍后重试。');
  }
  setTimeout(refreshFolders, 300);
});

window.addEventListener('keydown', (e) => { if (e.key === 'Escape') api.hide(); });

receive((packet, parseMs) => {
  const start = performance.now();
  switch (packet.kind) {
    case 'init':
      $('#workspaceEntry').hidden = !packet.botAvailable;
      if (packet.botAvailable && !$('#botEntry')) {
        const button = document.createElement('button');
        button.id = 'botEntry';
        button.textContent = 'dodo 对话 ↗';
        button.style.cssText = 'font-size:12px;color:inherit;padding:5px 9px;border:1px solid #97b6ce66;border-radius:14px;background:#80bad326;cursor:pointer';
        button.onclick = () => api.action('bot');
        $('.top .brand').after(button);
      }
      document.body.classList.add(packet.windows ? 'win' : 'mac');
      effortSettings.setStyle(packet.appearance);
      PLOW_STEPS = packet.intervals;
      styleId = STYLES.some(s => s.id === packet.style) ? packet.style : STYLES[0].id;
      $('#ver').textContent = 'v' + packet.version + ' · waterbird-i';
      if (!packet.announceUpdate) update = packet.update || update;
      renderUpdate(packet.update);
      book.init(packet.catalog, packet.position?.action);
      buildStyles();
      settings = packet.settings;
      runtime = packet.runtime;
      render();
      if (packet.position) {
        const { tab, scroll, tip, snooze } = packet.position;
        restoringTip = tip;
        $('#tip').open = tip;
        if (snooze) showSnooze(true);
        selectTab(tab);
        views.forEach((v, i) => { v.scrollTop = scroll[i]; });
        // 文件夹列表异步返回，内容足够高后才能恢复这一页的滚动位置。
        refreshFolders().then(() => { folderView.scrollTop = scroll[views.indexOf(folderView)]; });
      } else refreshFolders();
      moveInk();
      post({ kind: 'mounted' });
      break;
    case 'state':
      settings = packet.settings;
      runtime = packet.runtime;
      render();
      break;
    case 'appearance':
      if (packet.ticket === appearanceTicket) effortSettings.setStyle(packet.value);
      break;
    case 'notice':
      toast(packet.text);
      break;
    case 'update':
      renderUpdate(packet);
      break;
    case 'stats':
      stats = packet.stats;
      renderStats();
      break;
    case 'layout':
      publishDropZone();
      break;
    case 'shown':
      if (!packet.value) rememberPosition();
      shown = packet.value;
      book.visible(shown);
      showEffortPreview();
      if (shown) {
        const shell = $('#shell');
        shell.classList.remove('enter');
        void shell.offsetWidth;
        shell.classList.add('enter');
        moveInk();
      }
      publishDropZone();
      break;
    case 'display':
      if (shown) {
        if (packet.stage) book.draw(packet);
        if (packet.sky) {
          paintSky($('#sky'), packet.sky[0]);
          paintSky($('.hero .tile-sky'), packet.sky[1]);
        }
      }
      {
        const submitted = performance.now();
        const reply = { kind: 'painted', seq: packet.seq, parseMs, drawMs: submitted - start,
          submittedWallMs: performance.timeOrigin + submitted };
        if (window.xqDelayPanel) window.xqDelayPanel(reply);
        else post(reply);
      }
      break;
    case 'hover':
    case 'drop':
      dragAt(packet);
      break;
    case 'picked':
      decorate(packet.grant);
      break;
    case 'folders': {
      const p = waiting.get(packet.ticket);
      if (!p) break;
      waiting.delete(packet.ticket);
      if (packet.error) p.reject(new Error(packet.error));
      else p.resolve(packet.result);
      break;
    }
    default:
      if (window.xqLab) window.xqLab(packet);
  }
});
post({ kind: 'ready' });
