import { post, receive } from './bridge.js';
import { effortName, createEffortControl, createEffortMotion } from './effort.js';
import { createCollaboration } from './delegate.js';
import { createComposer } from './composer.js';
const $ = id => document.getElementById(id);
const bubble = document.body.classList.contains('bubble');
function add(parent, tag, text = '', style = '') {
  const el = document.createElement(tag);
  el.className = style;
  el.textContent = text;
  parent.append(el);
  return el;
}
function button(parent, text, fn, style) {
  const el = add(parent, 'button', text, style);
  el.onclick = fn;
  return el;
}
function section(id, parent = document.body) {
  const el = add(parent, 'div');
  el.id = id;
  return el;
}
function svg(parent, tag, cls, attr, value) {
  const el = document.createElementNS('http://www.w3.org/2000/svg', tag);
  el.setAttribute('class', cls);
  el.setAttribute(attr, value);
  parent.append(el);
  return el;
}
function windowIcon(target, path, restore) {
  const icon = svg(target, 'svg', 'window-icon', 'viewBox', '0 0 16 16');
  icon.setAttribute('aria-hidden', 'true');
  svg(icon, 'path', 'normal', 'd', path);
  if (restore) svg(icon, 'path', 'restore', 'd', restore);
}
const header = document.querySelector('header');
const close = $('close');
close.title = close.ariaLabel = '收起窗口 (Esc)';
close.onclick = () => post({kind:'hide'});
if (!bubble) header.onmousedown = e => {
  if (e.button === 0 && !e.target.closest('button')) post({kind:'move'});
};
const meta = section('meta', header);
const state = add(meta, 'span', '连接中');
state.id = 'state';
state.role = 'status';
const provider = add(meta, 'small', 'Codex');
const controls = bubble ? header : section('windowControls', header);
const start = button(controls, '', () => {
  switching = true;
  updateAction();
  input.focus();
  routed({kind:'new'});
});
start.id = 'new';
start.title = start.ariaLabel = '新对话';
button(header, '工作台 ↗', () => post({kind:'open',approvalKey:last?.approval?.key}), 'link').id = 'open';
let zoom;
if (!bubble) {
  windowIcon(start, 'M7.5 3h-4Q2 3 2 4.5v8Q2 14 3.5 14h8q1.5 0 1.5-1.5v-4M6 10l.5-2.5 5-5q1-1 2 0t0 2l-5 5Z');
  const minimize = button(controls, '', () => post({kind:'minimize'}));
  minimize.id = 'minimize';
  minimize.title = minimize.ariaLabel = '最小化';
  windowIcon(minimize, 'M2.5 8h11');
  zoom = button(controls, '', () => post({kind:'zoom'}));
  zoom.id = 'zoom';
  zoom.title = zoom.ariaLabel = '铺满工作区';
  windowIcon(zoom, 'M4 2.5h8q1.5 0 1.5 1.5v8q0 1.5-1.5 1.5H4q-1.5 0-1.5-1.5V4q0-1.5 1.5-1.5Z',
    'M5.5 4.5v-1Q5.5 2 7 2h5.5Q14 2 14 3.5V9q0 1.5-1.5 1.5h-1M3.5 5.5H9q1.5 0 1.5 1.5v5.5Q10.5 14 9 14H3.5Q2 14 2 12.5V7q0-1.5 1.5-1.5Z');
  close.textContent = '';
  windowIcon(close, 'M3.25 3.25l9.5 9.5m0-9.5-9.5 9.5');
}
controls.append(close);

const desk = bubble ? null : section('desk');
const main = bubble ? document.body : section('conversation', desk);
if (!bubble) {
  const grip = section('grip', desk);
  grip.title = '拖动调整窗口大小';
  grip.onpointerdown = e => {
    if (!e.isPrimary || e.button !== 0 || last?.zoomed) return;
    grip.setPointerCapture(e.pointerId);
    const dx = innerWidth - e.screenX, dy = innerHeight - e.screenY;
    grip.onpointermove = p => {
      if (grip.hasPointerCapture(p.pointerId)) {
        post({kind:'resize',width:dx+p.screenX,height:dy+p.screenY});
      }
    };
  };
}
const sidebar = !bubble && add(desk, 'aside');
if (sidebar) {
  sidebar.id = 'workspace';
  sidebar.ariaLabel = '工作目录、权限与活动';
  sidebar.tabIndex = -1;
  sidebar.hidden = true;
}
let workspaceReturn;
function openWorkspace(origin = input) {
  if (sidebar.hidden) return;
  tools.dismiss(false);
  workspaceReturn = origin;
  sidebar.className = 'expanded';
  sidebar.focus();
}
function closeWorkspace() {
  sidebar.className = '';
  const target = workspaceReturn;
  workspaceReturn = null;
  (target && !target.hidden && !target.disabled ? target : input).focus();
}
const history = section('history', main);
const stream = section('stream', history);
stream.tabIndex = 0;
stream.role = 'region';
stream.ariaLabel = '对话记录';
const latest = button(history, '↓ 最新消息', follow);
latest.id = 'latest';
latest.hidden = true;
const recent = bubble && section('recent', main);
if (recent) {
  recent.hidden = true;
  recent.ariaLabel = '最近对话';
  recent.role = 'group';
}
const progress = section('progress', main);
const reactProgress = !bubble && window.xqProgress?.mount(progress);
const error = section('error', main);
error.role = 'alert';
error.tabIndex = 0;
const question = section('question', main);
question.role = 'group';
const composer = section('composer', main);
const promptLine = bubble && add(composer, 'div', '', 'prompt-line');
const reactComposer = !bubble && window.xqProgress?.mountComposer?.(composer, {
  edit:editDraft, keyDown:inputKeyDown, submit, focusInput:() => input.focus(),
  remove:id => routed({kind:'removeFile', id}),
});
const input = reactComposer?.input || add(composer, 'textarea');
const row = reactComposer?.row || add(composer, 'div', '', 'row');
const path = add(row, 'span', '', 'path');
path.hidden = !bubble;
const counter = !reactComposer && add(row, 'small');
let actionRevision = 0, actionState;
const send = reactComposer?.send || createSendButton();
function createSendButton() {
  let pressed = null;
  const send = button(row, '发送', e => {
    const changed = pressed !== null && pressed !== actionRevision;
    pressed = null;
    if (changed || e?.detail > 1) return input.focus();
    submit();
  });
  send.id = 'send';
  send.onpointerdown = e => { if (e.button === 0) pressed = actionRevision; };
  send.onpointercancel = () => { pressed = null; };
  send.onkeydown = e => {
    if (!e.repeat && (e.key === ' ' || e.key === 'Enter')) pressed = actionRevision;
  };
  return send;
}
if (!reactComposer) {
  input.rows = 1;
  input.maxLength = 8000;
  input.oninput = editDraft;
  input.onkeydown = inputKeyDown;
}
const usage = section('usage', main);
usage.ariaLabel = 'Codex 订阅用量';
usage.role = 'group';
const tools = bubble ? null : createComposer({main, composer, row, usage, openWorkspace, add, button,
  decisionButton, workspaceCommand, routed, input, start, reactComposer});
let last, questionKey = -1, pending, switching = false, sequence = 0;
const chatDrafts = new Map();
let usageKey, planKey, expanded = false;
let following = true, followedHeight, followedWidth;
function follow() {
  following = true;
  followedHeight = stream.clientHeight;
  followedWidth = stream.clientWidth;
  stream.scrollTop = stream.scrollHeight;
  latest.hidden = true;
}
stream.onscroll = () => {
  // A WebView scale change can clamp scrollTop before ResizeObserver fires.
  if (following && (stream.clientHeight !== followedHeight || stream.clientWidth !== followedWidth)) {
    follow();
    return;
  }
  following = stream.scrollHeight - stream.clientHeight - stream.scrollTop < 32;
  latest.hidden = following;
};
if (!bubble) {
  new ResizeObserver(() => { if (following) follow(); }).observe(stream);
  // Short windows switch from scrolling the choices to scrolling the whole
  // card. The focused free-text field must stay reachable across that change.
  new ResizeObserver(() => {
    if (document.activeElement?.tagName === 'INPUT' && question.contains(document.activeElement)) {
      question.scrollTop = question.scrollHeight;
    }
  }).observe(question);
  input.focus();
}

function updateAction(stopping = false) {
  const {busy, ready, canStop, canNew, error} = last || {};
  const waiting = !!last?.access?.changing || !!last?.legacyProject || (!ready && !error && !canNew);
  const waitingLabel = last?.status === '正在核对会话状态' ? '核对中' : '连接中';
  start.disabled = switching || !!busy || !!pending || !(canNew ?? ready);
  const files = last?.attachments;
  const blank = !input.value.trim() && !files?.items.length;
  const disabled = busy ? stopping || !canStop : switching || waiting || (!!ready && (!!pending || !!files?.loading || blank));
  const label = busy ? (canStop ? '停止' : '正在停止') :
    switching ? '新建中' : waiting ? waitingLabel : !ready ? '重连' : pending ? '发送中' : '发送';
  const next = [last?.route, last?.action, label, disabled].join('/');
  if (actionState !== next) {
    actionState = next;
    actionRevision++;
  }
  const count = input.value.length >= 7600 ? input.value.length : 0;
  input.placeholder = ready ? (bubble ? '发送即开启新对话' : '给 dodo 发消息') : '可以先写草稿';
  if (reactComposer) {
    reactComposer.update({label, disabled, busy:!!busy, ready:!!ready, revision:actionRevision, count});
    return;
  }
  send.disabled = disabled;
  send.className = busy ? 'stop' : '';
  send.ariaLabel = send.title = send.textContent = label;
  counter.hidden = !count;
  counter.textContent = count ? count + ' / 8000' : '';
  input.ariaLabel = ready && !busy ? (bubble ? '按 Enter 开启新对话' : '给 dodo 发消息，按 Enter 发送') : '消息草稿';
}
function editDraft() {
  // Editing invalidates draft clearing, not the outstanding send.
  if (pending) pending.draft = null;
  updateAction();
}
function submit() {
  if (!last || send.disabled || last.picking || (bubble && (!last.editing || last.question))) return;
  input.focus();
  if (last.busy) {
    updateAction(true);
    return routed({kind:'stop', action:last.action});
  }
  if (!last.ready) return routed({kind:'retry'});
  const text = input.value.trim();
  const files = last.attachments?.items;
  if (!text && !files?.length) return;
  const token = Date.now().toString(36)+'-'+(++sequence);
  pending = {token, draft:input.value, action:last.action, route:last.route};
  updateAction();
  const packet = {kind:'send', text, token, action:last.action};
  if (files?.length) packet.attachments = files.map(f => f.id);
  if (collaboration?.consume()) packet.collaborate = true;
  routed(packet);
}
const composing = e => e.isComposing || e.keyCode === 229;
const plainEnter = e => e.key === 'Enter' && !e.shiftKey && !composing(e);
function inputKeyDown(e) {
  if (!plainEnter(e)) return;
  e.preventDefault();
  if (!e.repeat && !last?.busy && last?.ready) submit();
}
document.onkeydown = e => {
  if (composing(e) || last?.delegation) return;
  if (tools?.shortcut(e)) return;
  if (e.key === 'Escape') {
    e.preventDefault?.();
    if (e.repeat) return;
    if (last?.picking) return picker.closeMenu();
    if (tools?.dismiss()) return;
    if (sidebar?.className) return closeWorkspace();
    post({kind:last?.zoomed ? 'zoom' : 'hide'});
  }
  if (e.repeat && e.key === 'Enter' && e.target?.tagName === 'BUTTON') e.preventDefault();
};

let lastAnswer;
function deliberate(key, event) {
  if (event?.detail > 1 || event?.repeat || event && composing(event)) return false;
  if (event?.detail && Number.isFinite(event.clientX)) {
    const {clientX:x, clientY:y, timeStamp:time} = event;
    if (lastAnswer && lastAnswer.key !== key && time - lastAnswer.time < 500 &&
        Math.hypot(x - lastAnswer.x, y - lastAnswer.y) <= 6) return false;
    lastAnswer = {key, x, y, time};
  }
  return true;
}
function decisionButton(parent, label, key, submit, style) {
  let press;
  const b = button(parent, label, e => {
    const active = press;
    press = null;
    if (!active || b.disabled || !deliberate(key, e)) return;
    submit();
  }, style);
  b.onpointerdown = e => { press = e.button === 0 && e.isPrimary !== false; };
  b.onpointercancel = b.onblur = () => { press = null; };
  b.onkeydown = e => {
    if (e.key !== 'Enter' && e.key !== ' ') return;
    press = !composing(e) && !e.repeat && !e.ctrlKey && !e.metaKey && !e.altKey;
    if (!press) e.preventDefault();
  };
  return b;
}
const reactPrompt = !bubble && window.xqProgress?.mountPrompt?.(question, deliberate);
function setPromptDisabled(disabled) {
  if (reactPrompt) return reactPrompt.setDisabled(disabled);
  question.querySelectorAll('button').forEach(b => b.disabled = disabled);
}
function renderApproval(a) {
  const key = 'approval-' + a.key + (a.updating ? '-updating' : '');
  if (questionKey === key) return;
  questionKey = key;
  question.hidden = false;
  question.ariaLabel = '核对本次操作';
  function decide(decision) {
    if (questionKey !== key || last?.approval?.key !== a.key) return;
    setPromptDisabled(true);
    routed({kind:'decideApproval', key:a.key, decision});
  }
  if (reactPrompt) {
    reactPrompt.show({kind:'approval', approval:a, request:key, decide});
    question.scrollTop = 0;
    return;
  }
  question.replaceChildren();
  const summary = add(question, 'strong', a.summary, 'approval-summary');
  const info = add(question, 'div', '', 'approval-info');
  info.tabIndex = 0;
  if (!bubble && a.detail) add(info, 'pre', a.detail);
  if (a.reason) add(info, 'small', a.reason, 'caution');
  else if (a.updating) add(info, 'small', '正在核对最新状态…');
  else if (a.accept) add(info, 'small', '仅针对这一项操作，不会记住本次例外。');
  const bar = add(question, 'div', '', 'decisions');
  if (a.decline) decisionButton(bar, '拒绝', key, () => decide('decline'));
  const review = bubble && (a.review || summary.scrollWidth > summary.clientWidth);
  if (a.accept && !review) decisionButton(bar, '仅允许本次', key, () => decide('accept'), 'once');
  if (bubble) button(bar, '在工作台查看 ↗', () => post({kind:'open',approvalKey:a.key}), 'link');
  question.scrollTop = 0;
}
function focusReply(hadFocus, first, custom) {
  // 不打断主输入框里的草稿或输入法组合。
  if (hadFocus || document.activeElement === document.body ||
      (document.activeElement === input && !input.value && !first)) {
    if (first) first.focus();
    else {
      custom.focus({preventScroll:true});
      question.scrollTop = question.scrollHeight;
    }
  }
}
function renderQuestion(q) {
  if (questionKey === q?.key) {
    setPromptDisabled(false);
    return;
  }
  const hadFocus = question.contains(document.activeElement);
  questionKey = q?.key;
  if (!reactPrompt) question.replaceChildren();
  question.hidden = !q;
  if (!q) {
    if (reactPrompt) reactPrompt.show(null);
    if (!bubble && (hadFocus || document.activeElement === document.body)) input.focus();
    return;
  }
  question.ariaLabel = q.text;
  const answer = (text, event) => {
    if (questionKey !== q.key || !text.trim()) return;
    // WebView can restart the click count when a new question replaces
    // the first button. Keep keyboard activation independent of the pointer.
    if (!deliberate(q.key, event)) return;
    setPromptDisabled(true);
    routed({kind:'answer', key:q.key, text});
  };
  if (reactPrompt) {
    reactPrompt.show({kind:'question', question:q, answer});
    if (!q.approval) {
      question.scrollTop = 0;
      focusReply(hadFocus, question.querySelector('.option'), question.querySelector('input'));
    }
    return;
  }
  const choices = add(question, 'div', '', 'choices');
  add(choices, 'strong', q.text);
  if (q.approval) {
    add(choices, 'small', '无法核验此请求，请在工作台检查会话状态');
    return;
  }
  const options = q.options.map((opt, i) => {
    const b = button(choices, '', e => answer(opt.label, e), 'option');
    const number = add(b, 'span', String(i+1), 'number');
    number.ariaHidden = 'true';
    const label = add(b, 'span', opt.label);
    if (opt.description) add(label, 'small', opt.description);
    b.onkeydown = e => {
      if (composing(e) || e.altKey || e.ctrlKey || e.metaKey) return;
      const index = {ArrowUp:i-1, ArrowDown:i+1, Home:0, End:options.length-1}[e.key];
      if (index === undefined) return;
      e.preventDefault();
      options[(index + options.length) % options.length].focus();
    };
    return b;
  });
  question.scrollTop = 0;
  if (!bubble) {
    const reply = add(question, 'div', '', 'reply');
    const custom = add(reply, 'input');
    custom.placeholder = custom.ariaLabel = options.length ? '其他答案' : '输入你的答案';
    custom.maxLength = 2000;
    const submitAnswer = button(reply, '提交', e => {
      if (custom.value.trim()) answer(custom.value.trim(), e);
      else custom.focus();
    });
    submitAnswer.ariaLabel = '提交自定义答案';
    custom.onkeydown = e => {
      if (!plainEnter(e)) return;
      e.preventDefault();
      if (!e.repeat) submitAnswer.click();
    };
    focusReply(hadFocus, options[0], custom);
  } else {
    const open = button(question, '输入其他答案 ↗', () => post({kind:'open'}), 'link');
    if (choices.scrollHeight > choices.clientHeight || q.options.some(o => o.label.length > 120)) {
      open.textContent = '在工作台查看全部或输入答案 ↗';
    }
  }
}

let hoverUsed = false, resetTimer, feedbackTimer, refreshBaseline;

function clearUsage() {
  if (resetTimer != null) clearTimeout(resetTimer);
  if (feedbackTimer != null) clearTimeout(feedbackTimer);
  resetTimer = feedbackTimer = undefined;
  usage.replaceChildren();
}

function quotaCountdown(bar, resetsAt, {ready, refreshing, feedback}) {
  const date = new Date(resetsAt * 1000);
  const hasDate = resetsAt > 0 && Number.isFinite(date.getTime());
  const reset = button(bar, '', e => {
    if (reset.disabled || e?.detail > 1 || !usage.contains(reset)) return;
    reset.disabled = true;
    refreshBaseline = JSON.stringify(last.limits ?? null);
    routed({kind:'refresh'});
  }, 'quota-reset');
  reset.disabled = !ready || refreshing;
  const time = hasDate ? date.toLocaleString('zh-CN', {
    month:'numeric', day:'numeric', hour:'2-digit', minute:'2-digit',
  })+' 重置 · ' : '';
  reset.title = reset.ariaLabel = time + (ready ? '刷新额度和重置时间' : '等待 Codex 连接');
  if (refreshing) {
    reset.className += ' refreshing';
    reset.textContent = '刷新中…';
    return;
  }
  if (feedback) {
    const result = add(bar, 'small', feedback, 'quota-result');
    result.role = 'status';
    feedbackTimer = setTimeout(() => { result.hidden = true; feedbackTimer = undefined; }, 1800);
  }
  if (!hasDate) {
    reset.textContent = '刷新额度';
    return;
  }
  function tick() {
    const ms = date.getTime() - Date.now();
    if (ms <= 0) {
      reset.textContent = '等待刷新';
      resetTimer = undefined;
      return;
    }
    const minutes = Math.floor(ms / 60000);
    const hours = Math.floor(minutes / 60);
    reset.textContent = hours >= 24 ? Math.floor(hours / 24)+' 天 '+hours%24+' 小时' :
      hours ? hours+' 小时 '+minutes%60+' 分钟' : minutes ? minutes+' 分钟' : '不足 1 分钟';
    // 按显示精度刷新，沿用本次快照的重置时间，不轮询服务。
    const unit = hours >= 24 ? 3600000 : 60000;
    resetTimer = setTimeout(tick, Math.min(ms, ms % unit + 1));
  }
  tick();
}

function quotaWaves(fill) {
  // 三段等长曲线纵向错速循环，蓝光只描在前层的水面上。
  const back = svg(fill, 'svg', 'quota-wave back', 'viewBox', '0 0 20 156');
  const front = svg(fill, 'svg', 'quota-wave', 'viewBox', '0 0 20 156');
  const crest = 'M10 0C6 9 6 17 10 26S14 43 10 52S6 69 10 78S14 95 10 104S6 121 10 130S14 147 10 156';
  svg(back, 'path', 'water', 'd', 'M10 0C15 9 15 17 10 26S5 43 10 52S15 69 10 78S5 95 10 104S15 121 10 130S5 147 10 156H0V0Z');
  svg(front, 'path', 'water', 'd', crest+'H0V0Z');
  svg(front, 'path', 'halo', 'd', crest);
  svg(front, 'path', 'rim', 'd', crest);
}

function renderHoverUsage(source, tokens, lines, stale, planLabel, refresh) {
  const codex = source === 'Codex';
  // Rust 只在已确认 OAuth 的 Pi 悬停快照中保留本轮 tokens。
  usage.hidden = !codex && !Number.isFinite(tokens);
  if (usage.hidden) return;
  const card = add(usage, 'div', '', 'quota-card');
  const service = add(card, 'div', '', 'quota-service');
  add(service, 'i', '', 'engine-mark '+source.toLowerCase()).ariaHidden = 'true';
  add(service, 'strong', source);
  if (!codex || !lines.length) {
    add(service, 'span', codex ? '订阅额度暂不可用' : '本轮使用 '+tokens.toLocaleString()+' tokens');
    if (codex && refresh.ready) quotaCountdown(service, null, refresh);
    return;
  }
  if (stale) add(service, 'small', '缓存').title = '额度来自缓存，可能已过期';
  if (planLabel) add(service, 'span', 'ChatGPT '+planLabel, 'quota-plan').title = 'ChatGPT '+planLabel;
  const line = lines.find(w => w.windowDurationMins === 10080) || lines[0];
  const m = line.windowDurationMins;
  const name = m === 10080 ? '每周' : !m ? '订阅' : m%1440 === 0 ? m/1440+' 天' :
    m%60 ? m+' 分钟' : m/60+' 小时';
  const percent = Math.min(100, Math.max(0, line.usedPercent));
  const bar = add(card, 'div', '', 'quota-bar'+(percent >= 90 ? ' low' : ''));
  const fill = add(bar, 'div', '', 'quota-fill');
  fill.ariaHidden = 'true';
  quotaWaves(fill);
  add(bar, 'strong', name);
  const label = button(bar, '', () => update(!hoverUsed), 'quota-percent');
  const meter = add(bar, 'meter');
  meter.max = 100;
  quotaCountdown(bar, line.resetsAt, refresh);
  function update(showUsed) {
    hoverUsed = showUsed;
    const value = Math.round((showUsed ? percent : 100 - percent)*10)/10;
    fill.style.width = value+'%';
    fill.className = 'quota-fill'+(value === 0 || value === 100 ? ' end' : '');
    label.textContent = (showUsed ? '已用 ' : '')+value+'%';
    label.title = showUsed ? '点击查看剩余' : '点击查看已用';
    const mode = showUsed ? '已用' : '剩余';
    label.ariaLabel = name+mode+' '+value+'%，'+label.title;
    meter.ariaLabel = name+mode+'百分比';
    meter.value = value;
  }
  update(hoverUsed);
}

function renderUsage(limits, stale, ready, source = 'Codex', tokens, preview, refreshing = false) {
  const key = JSON.stringify([limits, stale, ready, source, tokens, preview, refreshing]);
  if (key === usageKey) return;
  usageKey = key;
  usage.ariaLabel = source === 'Codex' ? 'Codex 订阅用量' : source+' 用量';
  clearUsage();
  const lines = [limits?.primary, limits?.secondary].filter(l => Number.isFinite(l?.usedPercent));
  if (preview) {
    let feedback = '';
    if (refreshBaseline != null && last?.limitsRefreshing && !refreshing) {
      feedback = stale || !ready ? '未更新，可重试' :
        refreshBaseline === JSON.stringify(limits ?? null) ? '已是最新' : '已更新';
      refreshBaseline = undefined;
    }
    return renderHoverUsage(source, tokens, lines, stale, limits?.planLabel, {ready, refreshing, feedback});
  }
  if (bubble) usage.hidden = false;
  if (source === 'Antigravity' || source === 'Pi') {
    add(usage,'div', Number.isFinite(tokens) ? '本轮使用 '+tokens.toLocaleString()+' tokens' : source+' · 暂无订阅用量', 'notice');
    return;
  }
  if (!lines.length || stale) {
    const notice = add(usage, 'div', '', 'notice');
    add(notice, 'span', lines.length ? '用量来自缓存，可能已过期' : '订阅额度暂不可用');
    if (!bubble && ready) button(notice, '刷新', () => routed({kind:'refresh'}), 'link');
  }
  for (const l of lines) {
    const m = l.windowDurationMins;
    const name = m === 10080 ? '每周' : !m ? '订阅' : m%60 ? m+' 分钟' : m/60+' 小时';
    const line = add(usage, 'div', '', 'limit');
    const label = name+' 已用 '+l.usedPercent+'%';
    add(line, 'span', label);
    const meter = add(line, 'meter');
    meter.ariaLabel = name + ' 已用百分比';
    meter.max = 100;
    meter.value = l.usedPercent;
    if (l.usedPercent >= 90) meter.className = 'high';
    if (l.resetsAt) {
      const date = new Date(l.resetsAt*1000);
      if (Number.isFinite(date.getTime())) {
        const time = date.toLocaleString('zh-CN', {
          month:'numeric', day:'numeric', hour:'2-digit', minute:'2-digit',
        })+' 重置';
        add(line, 'small', time);
        line.title = label+' · '+time;
      }
    }
  }
}

function renderProgress(s) {
  const plan = s.busy || s.plan?.every(p => p.status === 'completed') ? s.plan : null;
  const hasRecent = bubble && !recent.hidden;
  const key = JSON.stringify([plan, s.activity, !!s.question, !!s.error, !!s.editing, !!s.previewOnly, hasRecent]);
  if (key === planKey) return;
  planKey = key;
  progress.hidden = !plan?.length && !s.activity && (!bubble || hasRecent || !!s.question || !!s.error);
  // 工作台试点由 React 独占子节点，仍由页面统一接收快照和控制容器。
  if (reactProgress) return reactProgress(plan, s.activity);
  const hadFocus = progress.contains(document.activeElement);
  const top = progress.scrollTop;
  progress.replaceChildren();
  if (!plan?.length) {
    expanded = false;
    if (!progress.hidden) add(progress, 'div', s.activity || (s.previewOnly ? '暂无对话' : '拖住头顶移动 · 点击身体对话'), 'summary');
    return;
  }
  const active = plan.find(p => p.status === 'inProgress');
  const n = plan.filter(p => p.status === 'completed').length;
  const label = n+'/'+plan.length+'　'+(active?.step || s.activity || (n === plan.length ? '计划已完成' : '任务计划'));
  if (bubble) {
    add(progress, 'div', label, 'summary').title = label;
    if (!s.question) {
      const bar = add(progress, 'progress');
      bar.max = plan.length;
      bar.value = n;
      bar.ariaLabel = '已完成的步骤';
    }
    return;
  }
  const toggle = button(progress, label, () => {
    expanded = !expanded;
    list.hidden = !expanded;
    toggle.ariaExpanded = String(expanded);
    progress.scrollTop = 0;
  }, 'summary');
  toggle.title = label;
  toggle.ariaExpanded = String(expanded);
  const list = add(progress, 'ol');
  list.hidden = !expanded;
  for (const item of plan) {
    const mark = {completed:'✓', inProgress:'›', pending:'○'}[item.status] || '·';
    add(list, 'li', mark+'  '+item.step, item.status === 'inProgress' ? 'current' : '');
  }
  progress.scrollTop = top;
  if (hadFocus) toggle.focus({preventScroll:true});
}
// 两种渲染路径共享同一组文本标记，模型输出不能成为 HTML 或可点击链接。
function inline(text) {
  const parts = [];
  let from = 0;
  for (const match of text.matchAll(/`([^`\n]+)`|\*\*([^*\n]+)\*\*/g)) {
    if (match.index > from) parts.push(['span', text.slice(from, match.index)]);
    parts.push([match[1] ? 'code' : 'strong', match[1] || match[2]]);
    from = match.index + match[0].length;
  }
  if (from < text.length) parts.push(['span', text.slice(from)]);
  return parts;
}
function botParts(text) {
  const result = [];
  const blocks = text.split(/^```[\w.+#-]*[ \t]*\r?$/m);
  blocks.forEach((part, i) => {
    if (i % 2) {
      result.push(['pre', part.replace(/^\r?\n|\r?\n$/g, '')]);
      return;
    }
    for (const chunk of part.replace(/^\n+|\n+$/g, '').split(/\r?\n(?:[ \t]*\r?\n)+/)) {
      if (!chunk) continue;
      const heading = chunk.match(/^#{1,6} +([^\n]+)$/);
      result.push([heading ? 'strong' : 'p', inline(heading ? heading[1] : chunk)]);
    }
  });
  return result;
}
function botText(el, text) {
  for (const [tag, content] of botParts(text)) {
    if (tag === 'pre') add(el, tag, content);
    else {
      const line = add(el, tag);
      for (const [kind, value] of content) add(line, kind, value);
    }
  }
}
function emptyTitle(s) {
  if (s.legacyProject) return '确认上次对话的项目';
  if (s.access?.changing) return '正在核对会话权限';
  if (s.approval) return '请核对下方操作';
  if (s.question) return '请回答下方问题';
  if (s.busy) return s.status;
  if (s.ready) return '';
  if (s.policyBlocked) return '目录与权限待确认';
  if (s.canNew) return '上次对话尚未恢复';
  return s.error ? '暂时无法连接' : s.status || '正在连接 Codex…';
}
function welcomeText(s) {
  const title = emptyTitle(s);
  if (!title) return {title:'想一起做点什么？', description:'点我的身体继续对话，拖住头顶移动。'};
  const description = s.legacyProject || (s.ready ? '' :
    s.canNew ? '重连或新建对话都会保留草稿。' : '就绪后再发送，草稿会保留在这里。');
  return {title, description, session:true};
}
function welcome(s) {
  const empty = section('empty', stream);
  const art = add(empty, 'div', '', 'snow');
  art.ariaHidden = 'true';
  art.append(document.querySelector('img').cloneNode());
  const {title, description, session} = welcomeText(s);
  if (session) empty.className = 'session';
  add(empty, 'h2', title);
  if (description) add(empty, 'p', description);
  if (s.legacyProject) {
    button(empty, '沿用此项目', () => routed({kind:'adoptProject',confirmed:true}), 'link');
    button(empty, '新建无项目对话', () => routed({kind:'clearProject',confirmed:true}), 'link');
  }
}
let recentKey;
function renderRecent(s, preview) {
  const turns = preview ? s.recent : null;
  const key = JSON.stringify([turns, s.route, s.action, s.busy, s.chatId]);
  if (key === recentKey) return;
  recentKey = key;
  recent.replaceChildren();
  recent.hidden = !turns?.length;
  if (recent.hidden) return;
  for (const turn of turns) {
    const item = button(recent, '', e => {
      if (e?.detail > 1 || !recent.contains(item) || item.disabled) return;
      routed({kind:'openRecent', id:turn.id});
    });
    item.disabled = !Number.isSafeInteger(turn.id) || (s.busy && turn.id !== s.chatId);
    item.title = item.disabled ? '本轮结束后可切换对话' : '在工作台继续对话';
    add(item, 'span', turn.user).title = turn.user;
    add(item, 'small', turn.workspace || '无项目').title = turn.workspace || '无项目';
  }
  recent.scrollTop = 0;
}
function openOpinion(details) {
  if (!details.open) return;
  following = false;
  latest.hidden = false;
  details.scrollIntoView?.({block:'nearest'});
}
const reactStream = !bubble && window.xqProgress?.mountStream?.(stream, {
  icon: header.querySelector('img').src,
  botParts, openOpinion,
  // React 提交后再读高度，保留等待渲染期间用户主动上翻的状态。
  afterRender() { if (following) follow(); },
});
function renderChat(s) {
  if (bubble && !s.editing) {
    stream.replaceChildren();
    return;
  }
  const {messages} = s;
  const old = last?.messages;
  const restart = messages.length
    ? !old?.length || messages.length > old.length && messages.at(-1).role === 'user'
    : old?.length !== 0 || s.provider !== last.provider || s.legacyProject !== last.legacyProject ||
      emptyTitle(s) !== emptyTitle(last);
  if (reactStream) {
    if (restart) following = true;
    const {provider, legacyProject, route, action} = s;
    const empty = messages.length ? null : welcomeText(s);
    if (empty && legacyProject) {
      empty.chooseProject = kind => {
        // 新快照可能已到达，而旧项目按钮还在屏幕上。
        if (last?.legacyProject === legacyProject && last.route === route && last.action === action &&
            !last.messages.length) routed({kind, confirmed:true});
      };
    }
    return reactStream({messages, provider, empty});
  }
  if (!messages.length) {
    if (bubble) {
      if (old?.length || !stream.children.length || last?.provider !== s.provider) {
        stream.replaceChildren();
        const blank = add(stream, 'div', '', 'quick-empty');
        add(blank, 'strong', '想一起做点什么？');
        add(blank, 'small', '发送将使用 '+s.provider+' 账户额度');
      }
      return;
    }
    if (!restart) return;
    stream.replaceChildren();
    welcome(s);
    follow();
    return;
  }
  if (!old?.length || old.length > messages.length) stream.replaceChildren();
  for (const [i, m] of messages.entries()) {
    const prev = old?.[i];
    let el = stream.children[i];
    if (el && prev?.text === m.text && prev.role === m.role && prev.source === m.source) continue;
    if (!el) el = add(stream, 'div');
    el.replaceChildren();
    if (m.role === 'opinion') {
      el.className = 'opinion';
      const details = add(el, 'details');
      const peer = m.peer || ((m.source || s.provider) === 'Antigravity' ? 'Codex' : 'Pi');
      add(details, 'summary', '查看 '+peer+' 的独立意见');
      add(details, 'p', m.text);
      details.ontoggle = () => openOpinion(details);
      continue;
    }
    el.className = m.role === 'user' ? 'user' : m.role === 'hint' ? 'hint' : 'bot';
    if (m.role !== 'bot') el.textContent = m.text;
    else {
      add(el, 'b', m.source ? 'dodo · '+m.source : 'dodo');
      botText(el, m.text);
    }
  }
  if (restart) follow();
}

const collaboration = bubble ? null : createCollaboration(row, input, post, add, button, effortName, revokeControls);
function routed(packet) {
  if (last?.route != null) {
    packet.route = last.route;
    packet.action ??= last.action;
  }
  post(packet);
}
function workspaceCommand(s, kind, mode) {
  const {revision, confirmation} = s.access;
  if (last?.route !== s.route || last?.action !== s.action || last?.access?.confirmation !== confirmation) return;
  const packet = {kind, mode, revision, confirmation, action:s.action, route:s.route};
  if (kind === 'sessionAccess') packet.confirmed = true;
  post(packet);
}
function revokeActions(s) {
  const a = s.access;
  if (!a?.saved && !a?.retry) return [];
  const revoke = (label, mode, style) => ({label, style, submit:() => workspaceCommand(s, 'revokeWorkspace', mode)});
  if (a.retry) return [revoke('重试保存撤销', 'retry')];
  const actions = [revoke(a.canStop ? '仅撤销' : '撤销授权', 'nextTurn')];
  if (a.canStop) actions.push(revoke('撤销并停止本轮', 'stopCurrent', 'caution'));
  return actions;
}
function revokeControls(parent, s) {
  parent.replaceChildren();
  for (const {label, submit, style} of revokeActions(s)) button(parent, label, submit, style);
}
function accessName(a) {
  return a?.mode === 'full' ? '完全访问' : a?.mode === 'auto' ? '自动审查' : '目录写入、联网';
}
function workspaceRecords(title, records, empty, describe) {
  const rows = (records || []).slice().reverse().map(r => ({
    text:describe(r),
    detail:new Date(r.at).toLocaleString('zh-CN', {hour12:false})+' · '+(r.directory || r.target),
    title:r.session ? r.source+' · 会话 '+r.session+' · 轮次 '+r.turn+' · 操作 '+r.operation : undefined,
  }));
  return {title, rows, empty};
}
const reactWorkspace = sidebar && window.xqProgress?.mountWorkspace?.(sidebar, deliberate);
let workspaceKey;
function renderWorkspace(s, capability) {
  const a = s.access;
  sidebar.hidden = !a;
  if (!a) {
    sidebar.className = '';
    workspaceReturn = null;
    if (reactWorkspace && workspaceKey !== undefined) reactWorkspace(null);
    workspaceKey = undefined;
    return;
  }
  const key = JSON.stringify([a,s.route,s.action,capability]);
  if (key === workspaceKey) return;
  workspaceKey = key;
  const next = a.next ? accessName(a) : '只读、禁网';
  const actions = revokeActions(s);
  const notes = [];
  let grant;
  if (actions.length) {
    if (a.saved) notes.push(!a.verified ? '已记录，尚未生效。当前 Codex CLI 尚未通过目录权限验证。' :
      a.next ? '已记住此目录的授权，直至你主动撤销。' : '已保存的授权未生效。');
    if (a.canStop) notes.push('仅撤销从下一轮生效。停止本轮无法撤回已完成的操作。');
  } else if (!a.current && s.provider !== 'Antigravity' && s.provider !== 'Pi') {
    if (!a.verified) notes.push('持久目录授权尚未生效。当前对话的权限可以用输入框下方的盾牌单独设置。');
    grant = {
      disabled:!a.canGrant, request:'grant-' + a.revision, label:a.verified ? '确认授权' : '确认记录授权',
      warning:'授权会保留至撤销。验证通过后，Codex 可直接修改上方目录并访问网络，联网不会逐站询问。外部内容可能诱导执行命令。',
      submit:() => {
        if (workspaceKey === key) workspaceCommand(s, 'grantWorkspace');
      },
    };
  }
  const records = [
    workspaceRecords('本次运行的活动', a.events, '暂无命令或文件活动', r => r.event),
    workspaceRecords('授权记录', a.history, '暂无目录授权', r =>
      ({grant:'记录授权', nextTurn:'撤销授权', stopCurrent:'撤销并请求停止'})[r.change]),
  ];
  if (reactWorkspace) {
    reactWorkspace({path:a.path, capability, next, warning:a.warning, notes, actions, grant, records, back:closeWorkspace});
    return;
  }
  sidebar.replaceChildren();
  const heading = add(sidebar, 'div', '', 'directory-title');
  add(heading, 'strong', '工作目录');
  button(heading, '返回对话', closeWorkspace, 'link');
  add(sidebar, 'div', a.path, 'directory-path');
  const scope = add(sidebar, 'section', '', 'scope');
  const line = (name, value) => {
    const el = add(scope, 'div', '', 'scope-line');
    add(el, 'span', name);
    add(el, 'b', value);
  };
  line('当前会话', capability);
  line('Codex 下轮', next);
  if (a.warning) add(scope, 'small', a.warning, 'caution');
  for (const note of notes) add(scope, 'small', note);
  if (actions.length) {
    const controls = add(scope, 'div', '', 'scope-actions');
    for (const {label, submit, style} of actions) button(controls, label, submit, style);
  } else if (grant) {
    const controls = add(scope, 'div', '', 'scope-actions');
    const authorize = button(controls, '授权目录写入和联网', () => {
      if (workspaceKey !== key) return;
      controls.replaceChildren();
      add(controls, 'small', grant.warning, 'caution');
      const cancel = button(controls, '取消', () => {
        workspaceKey = undefined;
        renderWorkspace(last, capability);
      });
      decisionButton(controls, grant.label, grant.request, grant.submit, 'once');
      cancel.focus();
    }, 'authorize');
    authorize.disabled = grant.disabled;
  }
  for (const {title, rows, empty} of records) {
    const box = add(sidebar, 'section', '', 'records');
    add(box, 'strong', title);
    if (!rows.length) {
      add(box, 'small', empty);
      continue;
    }
    const list = add(box, 'ol');
    for (const row of rows) {
      const line = add(list, 'li');
      add(line, 'span', row.text);
      add(line, 'small', row.detail);
      if (row.title) line.title = row.title;
    }
  }
}
function createPickerDom(sheet, options) {
  const {names, browse, select, load, login, commit} = options;
  const tabs = add(sheet, 'div', '', 'services');
  const tabsByName = {};
  for (const key of Object.keys(names)) {
    const tab = button(tabs, '', () => browse(key));
    tab.id = 'service-' + key;
    add(tab, 'i', '', 'engine-mark '+key);
    add(tab, 'span', names[key]);
    tabsByName[key] = tab;
  }
  const list = section('modelList', sheet);
  list.role = 'group';
  list.ariaLabel = '可用模型';
  const notice = section('modelNotice', sheet);
  notice.role = 'status';
  const tiers = section('tiers', sheet);
  const confirm = section('modelConfirm', sheet);
  confirm.hidden = true;
  confirm.role = 'alertdialog';
  const control = createEffortControl(tiers, commit);
  function showConfirm(value) {
    confirm.hidden = !value;
    if (!value) return;
    const {title, description, reset, key, cancel, accept} = value;
    confirm.replaceChildren();
    confirm.ariaLabel = title;
    add(confirm, 'strong', title);
    add(confirm, 'p', description);
    if (reset) add(confirm, 'small', reset);
    const bar = add(confirm, 'div', '', 'model-actions');
    const back = button(bar, '取消', cancel);
    back.id = 'cancelSwitch';
    decisionButton(bar, '切换并续聊', key, accept).id = 'confirmSwitch';
    back.focus();
  }
  function presses(buttons) {
    buttons.forEach((b,i) => b.onkeydown = e => {
      if (composing(e)) return;
      const j = {ArrowLeft:i-1, ArrowRight:i+1, ArrowUp:i-1, ArrowDown:i+1,
        Home:0, End:buttons.length-1}[e.key];
      if (j == null) return;
      e.preventDefault();
      buttons[(j+buttons.length)%buttons.length].focus();
    });
  }
  function draw({service, catalog, model, target, warning, choice}) {
    for (const [key, tab] of Object.entries(tabsByName)) tab.ariaPressed = String(service === key);
    const focused = list.contains(document.activeElement);
    list.replaceChildren();
    list.scrollTop = 0;
    tiers.hidden = !choice;
    notice.textContent = warning;
    notice.hidden = !warning;
    if (choice) control.draw(model, choice);
    control.show(!!choice);
    if (catalog.loading || !catalog.models.length) {
      const box = add(list, 'div', '', 'model-empty');
      add(box, 'i', '', 'engine-mark '+service);
      add(box, 'strong', catalog.loading ? '正在读取模型…' : catalog.error || '暂时没有可用模型');
      if (!catalog.loading) {
        if (catalog.login) {
          const signIn = button(box, '登录 Antigravity ↗', () => {
            signIn.disabled = true;
            login();
          }, 'link');
          signIn.id = 'loginAgy';
        } else button(box, '重新读取', load, 'link');
      }
      return;
    }
    const buttons = catalog.models.map(m => {
      const b = button(list, '', e => {
        if (!(e?.detail > 1)) select(m, b);
      }, 'model-item');
      add(b, 'span', m.name);
      if (m.preferred && service === 'codex') add(b, 'small', '默认');
      b.ariaPressed = String(m === model);
      b.title = m.id;
      return b;
    });
    presses(buttons);
    const row = buttons[catalog.models.indexOf(target)];
    row?.scrollIntoView?.({block:'nearest'});
    if (focused) (row || tabsByName[service]).focus({preventScroll:true});
    return row;
  }
  function hide() {
    confirm.hidden = true;
    control.show(false);
  }
  return {draw, showConfirm, hide, setStyle:control.setStyle};
}
function createPicker() {
  const prompt = bubble && button(promptLine, '发起新对话…', () => post({kind:'compose'}), 'prompt');
  if (prompt) prompt.id = 'prompt';
  const trigger = button(row, '', e => {
    if (e?.detail > 1 || last?.picker?.locked) return;
    post({kind:'picker', open:true});
  }, 'model-trigger');
  trigger.id = 'modelTrigger';
  trigger.hidden = true;
  const mark = add(trigger, 'i', '', 'engine-mark');
  const engine = add(trigger, 'span', '', 'engine-name');
  const level = add(trigger, 'span', '', 'level');
  add(trigger, 'i', '', 'chevron');
  if (!reactComposer) row.append(send);
  // The bubble uses its entire surface. A modal keeps the chat visible and
  // prevents clicks or keyboard input reaching the editor behind the picker.
  const dialog = !bubble && add(document.body, 'dialog', '', 'model-dialog');
  if (dialog) {
    trigger.ariaHasPopup = 'dialog';
    dialog.ariaLabel = '选择模型与思考强度';
    dialog.onclick = e => { if (e.target === dialog) closeMenu(); };
    dialog.oncancel = e => { e.preventDefault(); closeMenu(); };
  }
  const sheet = section('modelSheet', dialog || document.body);
  sheet.hidden = true;
  sheet.role = 'group';
  sheet.ariaLabel = '选择服务、模型与思考强度';
  const names = {codex:'Codex', antigravity:'Antigravity', pi:'Pi'};
  let current, service, shown, fingerprint, probing, saving, confirmation;
  const options = {
    names, browse, select, load, login:() => post({kind:'loginAgy'}),
    commit, deliberate, effortName, createEffortMotion,
  };
  const view = !bubble && window.xqProgress?.mountPicker?.(sheet, options) || createPickerDom(sheet, options);
  function browse(key) {
    if (service === key || saving || confirmation) return;
    probing = null;
    service = key;
    drawList();
    const source = current.picker[key];
    if (!source?.models.length && !source?.loading) load();
  }
  function commit(effort) {
    if (shown && !confirmation) save({...shown, effort});
  }
  function closeMenu() {
    if (confirmation) return cancelSwitch();
    probing = null;
    post({kind:'picker', open:false});
  }
  function load() {
    if (!current.picker[service]?.loading) post({kind:'models', provider:service});
  }
  function cancelSwitch() {
    const source = confirmation?.source;
    confirmation = null;
    view.showConfirm(null);
    source?.focus();
  }
  function save(choice, confirmed = false) {
    if (sheet.hidden || current.picker.locked || current.question || service !== choice.provider) return;
    if (saving) {
      // 按住方向键时只保留最后一次调档，等原生回执更新路由后再提交。
      if (saving.model === choice.model && saving.provider === choice.provider) saving.next = choice;
      return;
    }
    const {selected} = current.picker;
    if (selected?.provider === service && selected.model === choice.model && selected.effort === choice.effort) return;
    saving = {...choice};
    const packet = {kind:'selectModel', route:current.route, action:current.action, choice};
    if (confirmed) packet.confirmed = true;
    post(packet);
  }
  function requestSwitch(choice, model, source) {
    const {route, action} = current;
    const request = {
      source, key:'switch-'+route+'-'+service+'-'+model.id,
      title:'切换到 '+names[service]+'？',
      description:'下次发送将向 '+names[service]+' 附带近期问答。切换本身不会发送消息。',
      reset:current.access?.mode === 'auto' || current.access?.mode === 'full' ? '切换后会重置 Codex 临时权限。' : '',
      cancel:cancelSwitch,
      accept() {
        if (confirmation !== request || current.route !== route || current.action !== action) return;
        cancelSwitch();
        save(choice, true);
      },
    };
    confirmation = request;
    view.showConfirm(request);
  }
  function select(model, source) {
    if (sheet.hidden || confirmation || saving || !$('modelList').contains(source)) return;
    const catalog = current.picker[service];
    if (service === 'pi' && (catalog.checking || !catalog.checked?.includes(model.id))) {
      if (probing?.id !== model.id) probing = {id:model.id};
      drawList();
      return;
    }
    probing = null;
    const selected = current.picker.selected;
    if (selected?.provider === service && selected.model === model.id &&
        (model.efforts.length ? model.efforts.includes(selected.effort) : !selected.effort)) {
      return closeMenu();
    }
    const choice = {provider:service, model:model.id, effort:model.default || ''};
    if (catalog.handoff) return requestSwitch(choice, model, source);
    save(choice);
  }
  function listKey() {
    const {picker, action, route} = current;
    return JSON.stringify([service, picker[service], picker.selected, picker.warning, action, route]);
  }
  function drawList(next) {
    fingerprint = listKey();
    const {picker} = current;
    const catalog = picker[service] || {models:[]};
    const options = catalog.loading ? [] : catalog.models;
    const selected = picker.selected;
    const model = selected?.provider === service ? options.find(m => m.id === selected.model) :
      !selected && service === 'codex' ? options.find(m => m.preferred) || options[0] : null;
    const requested = probing && options.find(m => m.id === probing.id);
    const checking = requested && (catalog.checking || !catalog.checked?.includes(requested.id));
    shown = null;
    if (!requested && model && (service !== 'pi' || catalog.checked?.includes(model.id))) {
      const level = next?.effort ?? selected?.effort;
      const effort = model.efforts.includes(level) ? level : model.default || '';
      shown = {provider:service, model:model.id, effort};
    }
    const warning = checking ? '正在核对 '+requested.name+' 的思考档位…' : picker.warning || '';
    const row = view.draw({service, catalog, model, target:requested || model, warning, choice:shown});
    // 浏览标签和绘制默认项都不提交。Pi 只完成当前这次明确点选的核验。
    if (checking) {
      if (catalog.checking) probing.sent = catalog.checking === requested.id;
      else if (!probing.sent) {
        probing.sent = true;
        post({kind:'piLevels', model:requested.id});
      }
      return;
    }
    probing = null;
    if (requested) select(requested, row);
  }
  if (bubble) window.addEventListener('blur', () => {
    if (last?.editing) post({kind:'blur'});
  });
  function render(s) {
    const p = s.picker;
    trigger.hidden = !p;
    if (!p) return;
    const selected = p.selected;
    const source = selected?.provider || 'codex';
    mark.className = 'engine-mark '+source;
    engine.textContent = p.name || selected?.model || 'Codex 默认';
    level.textContent = selected ? effortName(selected.effort, s.appearance?.chinese) : '自动';
    trigger.title = p.locked ? '本轮结束后可切换' : names[source]+' · '+engine.textContent+' · 思考强度 '+level.textContent;
    trigger.ariaLabel = '选择模型与思考强度，'+trigger.title;
    trigger.disabled = !!(p.locked || s.question || pending || switching);
    const active = !!s.picking && !p.locked && !s.question;
    trigger.ariaExpanded = String(active);
    const entering = active && sheet.hidden;
    const changed = current?.route !== s.route || current?.action !== s.action;
    const advanced = current && current.route + 1 === s.route && current.action === s.action;
    current = s;
    sheet.hidden = !active;
    view.setStyle(s.appearance);
    if (bubble) {
      promptLine.hidden = !!s.editing;
      prompt.hidden = !!s.editing;
      prompt.textContent = input.value ? '继续编辑新对话草稿…' : s.busy ? '查看对话进度…' : '发起新对话…';
      composer.hidden = !!s.previewOnly || active || !!s.question;
      input.hidden = !s.editing;
    } else if (active) {
      const {top, right} = trigger.getBoundingClientRect();
      dialog.style.setProperty('--anchor', Math.max(8, innerHeight - top + 6) + 'px');
      dialog.style.setProperty('--anchor-right', innerWidth - right + 'px');
      if (entering) dialog.showModal();
    } else if (dialog.open) {
      dialog.close();
      if (!s.question) input.focus();
    }
    if (!active) {
      fingerprint = '';
      probing = saving = confirmation = shown = null;
      view.hide();
      if (s.editing && !s.question && (!last?.editing || last?.picking || last?.question)) input.focus();
      return;
    }
    let next;
    const failed = saving && p.warning;
    if (entering || changed || failed) {
      if (advanced && !failed && saving && selected?.provider === saving.provider &&
          selected.model === saving.model && selected.effort === saving.effort) next = saving.next;
      probing = saving = null;
      service = source;
    }
    if (entering || failed || listKey() !== fingerprint) {
      if (confirmation) cancelSwitch();
      drawList(next);
      if (entering) {
        $('service-' + service).focus();
        if (!p[source].models.length && !p[source].loading && !p[source].error) load();
      }
      if (next && shown?.effort === next.effort) save(next);
    }
  }
  return {render, closeMenu};
}
const picker = createPicker();

receive(s => {
  if (bubble && s.kind === 'tipHidden') {
    usageKey = undefined;
    refreshBaseline = undefined;
    clearUsage();
    return;
  }
  // 复用待答时的布局和输入限制。批准只能走独立的审批消息。
  if (s.approval) s.question = {key:'approval-' + s.approval.key};
  if (!bubble && s.focusChat && last && last.chatId !== s.chatId) {
    // 切换历史时不把未发送的文字带进另一条会话。普通新建和换项目仍沿用原草稿。
    if (input.value) chatDrafts.set(last.chatId, input.value);
    input.value = chatDrafts.get(s.chatId) || '';
    chatDrafts.delete(s.chatId);
    if (chatDrafts.size > 3) chatDrafts.delete(chatDrafts.keys().next().value);
    pending = null;
    switching = false;
  }
  if (last && last.provider !== s.provider) {
    // Both harnesses share this composer. Retire only provider-owned controls.
    pending = null; switching = false;
    questionKey = -1; planKey = undefined;
  }
  const preview = bubble && Array.isArray(s.recent) && !s.editing && !s.picking && !s.question;
  if (bubble && s.picker) {
    document.body.className = 'bubble enabled' + (preview ? ' preview' : '') +
      (s.editing ? ' editing' : '') + (s.picking && !s.picker.locked && !s.question ? ' picking' : '');
  }
  if (bubble) {
    if (header.hidden !== preview) {
      header.hidden = preview;
      (preview ? promptLine : header).append($('open'), close);
    }
    $('open').hidden = !!s.previewOnly;
    renderRecent(s, preview);
  }
  $('title').textContent = $('title').title = preview ? '' : s.title || '雪栖 · dodo';
  state.textContent = s.approval ? '等待审批' : s.question ? (s.question.options?.length ? '等你选择' : '等你回答') : s.status;
  provider.textContent = s.provider || 'Codex';
  provider.hidden = state.textContent.includes(provider.textContent);
  state.className = s.question ? 'waiting' : s.error ? 'failed' : s.busy ? 'working' : s.ready ? 'ready' : '';
  // Usage updates can still describe the old conversation after clicking New.
  if (s.action == null || s.action !== last?.action || s.busy || s.error || !s.ready) switching = false;
  if (pending && s.accepted === pending.token) {
    if (input.value === pending.draft) input.value = '';
    pending = null;
    following = true;
  } else if (pending && !s.busy && (s.error || last?.busy || !s.ready || pending.action !== s.action || pending.route !== s.route)) {
    // A cancelled or stale command has no acceptance token. Keep the draft.
    pending = null;
  }
  const capability = s.provider === 'Antigravity' || s.provider === 'Pi' ? '仅对话' : s.policyBlocked ? '权限待核验' :
    s.access?.current ? accessName(s.access) : '只读、禁网';
  path.textContent = path.title = s.policyBlocked ? '目录与权限待确认' : capability + (s.cwd ? ' · ' + s.cwd : '');
  if (bubble && s.access && !s.question && !s.error) state.textContent += ' · ' + capability;
  if (sidebar) renderWorkspace(s, capability);
  renderChat(s);
  if (s.approval) renderApproval(s.approval);
  else renderQuestion(s.question);
  error.hidden = !s.error && !s.reviewChanged;
  if (s.error !== last?.error || s.reviewChanged !== last?.reviewChanged) {
    error.textContent = (s.reviewChanged ? '浮窗中的审批已处理或已变化，请重新核对当前内容。' : '') + (s.error || '');
  }
  renderProgress(s);
  if (bubble && s.editing && !s.activity && !s.plan?.length) progress.hidden = true;
  if (refreshBaseline != null && (!preview || last.route !== s.route || last.provider !== s.provider ||
      (last.action !== s.action && !last.limitsRefreshing && !s.limitsRefreshing))) {
    // 旧会话的点击可能被宿主拒绝，不能让新会话沿用禁用状态或成功提示。
    refreshBaseline = usageKey = undefined;
  }
  renderUsage(s.limits, s.limitsStale, s.ready, s.provider, s.tokens, preview, s.limitsRefreshing);
  picker.render(s);
  collaboration?.render(s);
  if (zoom) {
    zoom.ariaPressed = String(!!s.zoomed);
    zoom.title = zoom.ariaLabel = s.zoomed ? '还原窗口 (Esc)' : '铺满工作区';
    tools.render(s, !!pending || switching);
    if (s.openWorkspace) openWorkspace();
    if (s.focusChat) {
      tools.dismiss(false);
      sidebar.className = '';
      follow();
      if (!s.question && !s.delegation) input.focus();
    }
  }
  last = {...s};
  updateAction();
  if (bubble && !s.editing) send.disabled = true;
  if (!reactStream && (!bubble || s.editing) && following) follow();
});
progress.hidden = question.hidden = error.hidden = true;
updateAction();
post({kind:'ready'});
