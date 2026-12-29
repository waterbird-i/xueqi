import { post, receive } from './bridge.js';
import { effortName, createEffortControl } from './effort.js';
import { createCollaboration } from './delegate.js';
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
const start = button(header, '新对话', () => {
  switching = true;
  updateAction();
  input.focus();
  routed({kind:'new'});
}, 'link');
start.id = 'new';
button(header, '工作台 ↗', () => post({kind:'open',approvalKey:last?.approval?.key}), 'link').id = 'open';
header.append(close);

const desk = bubble ? null : section('desk');
const main = bubble ? document.body : section('conversation', desk);
const sidebar = !bubble && add(desk, 'aside');
const drawers = !bubble && button(meta, '目录与权限', () => {
  sidebar.className = sidebar.className ? '' : 'expanded';
  drawers.ariaExpanded = String(!!sidebar.className);
}, 'link');
if (sidebar) {
  sidebar.id = 'workspace';
  sidebar.ariaLabel = '工作目录、权限与活动';
  sidebar.hidden = drawers.hidden = true;
  drawers.id = 'workspaceToggle';
}
const recent = bubble && section('recent', main);
if (recent) {
  recent.hidden = true;
  recent.ariaLabel = '最近对话';
  recent.role = 'group';
}
const history = section('history', main);
const stream = section('stream', history);
stream.tabIndex = 0;
stream.role = 'region';
stream.ariaLabel = '对话记录';
const latest = button(history, '↓ 最新消息', follow);
latest.id = 'latest';
latest.hidden = true;
const progress = section('progress', main);
const error = section('error', main);
error.role = 'alert';
error.tabIndex = 0;
const question = section('question', main);
question.role = 'group';
const composer = section('composer', main);
const input = add(composer, 'textarea');
input.rows = 1;
input.maxLength = 8000;
const row = add(composer, 'div', '', 'row');
const path = add(row, 'span', '', 'path');
const counter = add(row, 'small');
const send = button(row, '发送', e => {
  const changed = pressed !== null && pressed !== actionRevision;
  pressed = null;
  if (changed || e?.detail > 1) return input.focus();
  submit();
});
send.id = 'send';
// Remember the action at press time. The same DOM button can become
// Send while a pointer or the space bar is still held down on Stop.
let actionRevision = 0, actionState, pressed = null;
send.onpointerdown = e => { if (e.button === 0) pressed = actionRevision; };
send.onpointercancel = () => { pressed = null; };
send.onkeydown = e => {
  if (!e.repeat && (e.key === ' ' || e.key === 'Enter')) pressed = actionRevision;
};
const usage = section('usage', main);
usage.ariaLabel = 'Codex 订阅用量';
usage.role = 'group';
const chatDrafts = new Map();
let last, questionKey = -1, pending, switching = false, sequence = 0;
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

function updateAction() {
  const {busy, ready, canStop, canNew, error} = last || {};
  const waiting = !ready && !error && !canNew;
  const waitingLabel = last?.status === '正在核对会话状态' ? '核对中' : '连接中';
  start.disabled = switching || !!busy || !!pending || !(canNew ?? ready);
  send.disabled = busy ? !canStop : switching || waiting || (ready && (!!pending || !input.value.trim()));
  send.textContent = busy ? (canStop ? '停止' : '正在停止') :
    switching ? '新建中' : waiting ? waitingLabel : !ready ? '重连' : pending ? '发送中' : '发送';
  const next = [last?.route, last?.action, send.textContent, send.disabled].join('/');
  if (actionState !== next) {
    actionState = next;
    actionRevision++;
  }
  send.className = busy ? 'stop' : '';
  if (bubble) send.ariaLabel = send.title = send.textContent;
  counter.hidden = input.value.length < 7600;
  counter.textContent = counter.hidden ? '' : input.value.length + ' / 8000';
  input.placeholder = ready ? (bubble ? '发起新对话' : '给 dodo 发消息') : '可以先写草稿';
  input.ariaLabel = ready && !busy ? '给 dodo 发消息，按 Enter 发送' : '消息草稿';
  const sample = $('sample');
  if (sample) sample.disabled = busy || !!input.value;
}
input.oninput = () => {
  // Editing invalidates draft clearing, not the outstanding send.
  if (pending) pending.draft = null;
  updateAction();
};
function submit() {
  if (!last || send.disabled || last.picking || (bubble && (!last.editing || last.question))) return;
  input.focus();
  if (last.busy) {
    send.disabled = true;
    return routed({kind:'stop', action:last.action});
  }
  if (!last.ready) return routed({kind:'retry'});
  const text = input.value.trim();
  if (!text) return;
  const token = Date.now().toString(36)+'-'+(++sequence);
  pending = {token, draft:input.value, action:last.action, route:last.route};
  updateAction();
  const packet = {kind:'send', text, token, action:last.action};
  if (collaboration?.consume()) packet.collaborate = true;
  routed(packet);
}
const composing = e => e.isComposing || e.keyCode === 229;
const plainEnter = e => e.key === 'Enter' && !e.shiftKey && !composing(e);
input.onkeydown = e => {
  if (!plainEnter(e)) return;
  e.preventDefault();
  if (!e.repeat && !last?.busy && last?.ready) submit();
};
document.onkeydown = e => {
  if (composing(e)) return;
  if (e.key === 'Escape') {
    e.preventDefault?.();
    if (!e.repeat) post(last?.picking ? {kind:'picker',open:false} : {kind:'hide'});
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
function renderApproval(a) {
  const key = 'approval-' + a.key + (a.updating ? '-updating' : '');
  if (questionKey === key) return;
  questionKey = key;
  question.replaceChildren();
  question.hidden = false;
  question.ariaLabel = '核对本次操作';
  const summary = add(question, 'strong', a.summary, 'approval-summary');
  const info = add(question, 'div', '', 'approval-info');
  info.tabIndex = 0;
  if (!bubble && a.detail) add(info, 'pre', a.detail);
  if (a.reason) add(info, 'small', a.reason, 'caution');
  else if (a.updating) add(info, 'small', '正在核对最新状态…');
  else if (a.accept) add(info, 'small', '仅针对这一项操作，不会记住本次例外。');
  const bar = add(question, 'div', '', 'decisions');
  function decide(decision) {
    if (questionKey !== key || last?.approval?.key !== a.key) return;
    bar.querySelectorAll('button').forEach(b => b.disabled = true);
    routed({kind:'decideApproval', key:a.key, decision});
  }
  if (a.decline) decisionButton(bar, '拒绝', key, () => decide('decline'));
  const review = bubble && (a.review || summary.scrollWidth > summary.clientWidth);
  if (a.accept && !review) decisionButton(bar, '仅允许本次', key, () => decide('accept'), 'once');
  if (bubble) button(bar, '在工作台查看 ↗', () => post({kind:'open',approvalKey:a.key}), 'link');
  question.scrollTop = 0;
}
function renderQuestion(q) {
  if (questionKey === q?.key) {
    question.querySelectorAll('button').forEach(b => b.disabled = false);
    return;
  }
  const hadFocus = question.contains(document.activeElement);
  questionKey = q?.key;
  question.replaceChildren();
  question.hidden = !q;
  if (!q) {
    if (!bubble && (hadFocus || document.activeElement === document.body)) input.focus();
    return;
  }
  question.ariaLabel = q.text;
  const choices = add(question, 'div', '', 'choices');
  add(choices, 'strong', q.text);
  if (q.approval) {
    add(choices, 'small', '无法核验此请求，请在工作台检查会话状态');
    return;
  }
  const answer = (text, event) => {
    if (questionKey !== q.key || !text.trim()) return;
    // WebView can restart the click count when a new question replaces
    // the first button. Keep keyboard activation independent of the pointer.
    if (!deliberate(q.key, event)) return;
    question.querySelectorAll('button').forEach(b => b.disabled = true);
    routed({kind:'answer', key:q.key, text});
  };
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
    // Leave a draft and IME composition alone when a new prompt arrives.
    if (hadFocus || document.activeElement === document.body ||
        (document.activeElement === input && !input.value && !options.length)) {
      if (options.length) options[0].focus();
      else {
        custom.focus({preventScroll:true});
        question.scrollTop = question.scrollHeight;
      }
    }
  } else {
    const open = button(question, '输入其他答案 ↗', () => post({kind:'open'}), 'link');
    if (choices.scrollHeight > choices.clientHeight || q.options.some(o => o.label.length > 120)) {
      open.textContent = '在工作台查看全部或输入答案 ↗';
    }
  }
}

function renderUsage(limits, stale, ready, source, tokens) {
  if (source === 'Antigravity') {
    usageKey = undefined;
    usage.ariaLabel = 'Antigravity 用量';
    usage.replaceChildren();
    add(usage,'div', Number.isFinite(tokens) ? '本轮使用 '+tokens.toLocaleString()+' tokens' : 'Antigravity · 暂无订阅用量', 'notice');
    return;
  }
  usage.ariaLabel = 'Codex 订阅用量';
  const key = JSON.stringify([limits, stale, ready]);
  if (key === usageKey) return;
  usageKey = key;
  usage.replaceChildren();
  const lines = [limits?.primary, limits?.secondary].filter(l => Number.isFinite(l?.usedPercent));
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
function renderProgress(s) {
  const plan = s.busy || s.plan?.every(p => p.status === 'completed') ? s.plan : null;
  const hasRecent = bubble && !recent.hidden;
  const key = JSON.stringify([plan, s.activity, !!s.question, !!s.error, !!s.editing, !!s.previewOnly, hasRecent]);
  if (key === planKey) return;
  planKey = key;
  const hadFocus = progress.contains(document.activeElement);
  const top = progress.scrollTop;
  progress.replaceChildren();
  progress.hidden = !plan?.length && !s.activity && (!bubble || hasRecent || !!s.question || !!s.error);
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
// Only decorate text. Model output never becomes HTML or a clickable URL.
function inline(parent, text) {
  let from = 0;
  for (const match of text.matchAll(/`([^`\n]+)`|\*\*([^*\n]+)\*\*/g)) {
    if (match.index > from) add(parent, 'span', text.slice(from, match.index));
    add(parent, match[1] ? 'code' : 'strong', match[1] || match[2]);
    from = match.index + match[0].length;
  }
  if (from < text.length) add(parent, 'span', text.slice(from));
}
function botText(el, text) {
  const blocks = text.split(/^```[\w.+#-]*[ \t]*\r?$/m);
  blocks.forEach((part, i) => {
    if (i % 2) {
      add(el, 'pre', part.replace(/^\r?\n|\r?\n$/g, ''));
      return;
    }
    for (const chunk of part.replace(/^\n+|\n+$/g, '').split(/\r?\n(?:[ \t]*\r?\n)+/)) {
      if (!chunk) continue;
      const heading = chunk.match(/^#{1,6} +([^\n]+)$/);
      inline(add(el, heading ? 'strong' : 'p'), heading ? heading[1] : chunk);
    }
  });
}
function emptyTitle(s) {
  if (s.approval) return '请核对下方操作';
  if (s.question) return '请回答下方问题';
  if (s.busy) return s.status;
  if (s.ready) return '';
  if (s.policyBlocked) return '目录与权限待确认';
  if (s.canNew) return '上次对话尚未恢复';
  return s.error ? '暂时无法连接' : s.status || '正在连接 Codex…';
}
function welcome(s) {
  const empty = section('empty', stream);
  const art = add(empty, 'div', '', 'snow');
  art.ariaHidden = 'true';
  art.append(document.querySelector('img').cloneNode());
  const title = emptyTitle(s);
  if (title) {
    empty.className = 'session';
    add(empty, 'h2', title);
    if (!s.ready) {
      add(empty, 'p', s.canNew ? '重连或新建对话都会保留草稿。' : '就绪后再发送，草稿会保留在这里。');
    }
    return;
  }
  add(empty, 'h2', '想一起做点什么？');
  add(empty, 'p', '点我的身体继续对话，拖住头顶移动。');
  if (s.provider === 'Antigravity') {
    add(empty, 'small', '独立会话 · 发送将使用 Antigravity 额度');
    return;
  }
  button(empty, '试试浮窗 · 选择专注时长', () => {
    if (input.value) return;
    input.value = '请用 dodo_choose 工具让我在 15、25、45 分钟中选一个专注时长。收到选择后，给我一条简短的专注建议。';
    updateAction();
    input.focus();
  }).id = 'sample';
  add(empty, 'small', '发送消息将使用你的 Codex 额度');
}
function renderChat(s) {
  if (bubble && !s.editing) {
    stream.replaceChildren();
    return;
  }
  const {messages} = s;
  const old = last?.messages;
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
    if (old?.length === 0 && s.provider === last.provider && emptyTitle(s) === emptyTitle(last)) return;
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
      const peer = (m.source || s.provider) === 'Antigravity' ? 'Codex' : 'Antigravity';
      add(details, 'summary', '查看 '+peer+' 的独立意见');
      add(details, 'p', m.text);
      details.ontoggle = () => {
        if (details.open) {
          following = false;
          latest.hidden = false;
          details.scrollIntoView?.({block:'nearest'});
        }
      };
      continue;
    }
    el.className = m.role === 'user' ? 'user' : m.role === 'hint' ? 'hint' : 'bot';
    if (m.role !== 'bot') el.textContent = m.text;
    else {
      add(el, 'b', m.source ? 'dodo · '+m.source : 'dodo');
      botText(el, m.text);
    }
  }
  if (!old?.length || messages.length > old.length && messages.at(-1).role === 'user') follow();
}

// Both windows share the picker. Keep pending changes local until
// Apply, including when the service tab is switched or a usage update arrives.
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
  post({kind, mode, revision, confirmation, action:s.action, route:s.route});
}
function revokeControls(parent, s) {
  const a = s.access;
  parent.replaceChildren();
  if (!a?.saved && !a?.retry) return;
  const revoke = mode => workspaceCommand(s, 'revokeWorkspace', mode);
  if (a.retry) {
    button(parent, '重试保存撤销', () => revoke('retry'));
    return;
  }
  button(parent, a.canStop ? '仅撤销' : '撤销授权', () => revoke('nextTurn'));
  if (a.canStop) button(parent, '撤销并停止本轮', () => revoke('stopCurrent'), 'caution');
}
let workspaceKey;
function renderWorkspace(s, capability) {
  const a = s.access;
  sidebar.hidden = drawers.hidden = !a;
  if (!a) return;
  const key = JSON.stringify([a,s.route,s.action,capability]);
  if (key === workspaceKey) return;
  workspaceKey = key;
  sidebar.replaceChildren();
  const heading = add(sidebar, 'div', '', 'directory-title');
  add(heading, 'strong', '工作目录');
  button(heading, '返回对话', () => {
    sidebar.className = '';
    drawers.ariaExpanded = 'false';
    drawers.focus();
  }, 'link');
  add(sidebar, 'div', a.path, 'directory-path');
  const scope = add(sidebar, 'section', '', 'scope');
  const line = (name, value) => {
    const el = add(scope, 'div', '', 'scope-line');
    add(el, 'span', name);
    add(el, 'b', value);
  };
  line('当前会话', capability);
  line('Codex 下轮', a.next ? '目录写入、联网' : '只读、禁网');
  if (a.warning) add(scope, 'small', a.warning, 'caution');
  if (a.saved || a.retry) {
    if (a.saved) add(scope, 'small', !a.verified ? '已记录，尚未生效。当前 Codex CLI 尚未通过目录权限验证。' :
      a.next ? '已记住此目录的授权，直至你主动撤销。' : '已保存的授权未生效。');
    if (a.canStop) add(scope, 'small', '仅撤销从下一轮生效。停止本轮无法撤回已完成的操作。');
    revokeControls(add(scope, 'div', '', 'scope-actions'), s);
  } else if (s.provider !== 'Antigravity') {
    if (!a.verified) add(scope, 'small', '当前 Codex CLI 尚未通过目录权限验证，记录授权后仍保持只读。');
    if (a.current) add(scope, 'small', '已撤销。当前轮次仍可写入和联网，可在输入区停止本轮。', 'caution');
    const controls = add(scope, 'div', '', 'scope-actions');
    const grant = button(controls, '授权目录写入和联网', () => {
      if (workspaceKey !== key) return;
      controls.replaceChildren();
      add(controls, 'small', '授权会保留至撤销。验证通过后，Codex 可直接修改上方目录并访问网络，联网不会逐站询问。外部内容可能诱导执行命令。', 'caution');
      const cancel = button(controls, '取消', () => {
        workspaceKey = undefined;
        renderWorkspace(last, capability);
      });
      decisionButton(controls, a.verified ? '确认授权' : '确认记录授权', 'grant-' + a.revision, () => {
        if (workspaceKey === key) workspaceCommand(s, 'grantWorkspace');
      }, 'once');
      cancel.focus();
    }, 'authorize');
    grant.disabled = !a.canGrant;
  }
  function records(title, records, empty, describe) {
    const box = add(sidebar, 'section', '', 'records');
    add(box, 'strong', title);
    if (!records?.length) return add(box, 'small', empty);
    const list = add(box, 'ol');
    for (const r of records.slice().reverse()) {
      const line = add(list, 'li');
      add(line, 'span', describe(r));
      const when = new Date(r.at);
      add(line, 'small', when.toLocaleString('zh-CN', {hour12:false})+' · '+(r.directory || r.target));
      if (r.session) line.title = r.source+' · 会话 '+r.session+' · 轮次 '+r.turn+' · 操作 '+r.operation;
    }
  }
  records('本次运行的活动', a.events, '暂无命令或文件活动', r => r.event);
  records('授权记录', a.history, '暂无目录授权', r =>
    ({grant:'记录授权', nextTurn:'撤销授权', stopCurrent:'撤销并请求停止'})[r.change]);
}
function createPicker() {
  const prompt = bubble && button(composer, '发起新对话…', () => post({kind:'compose'}), 'prompt');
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
  row.append(send);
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
  const head = add(sheet, 'div', '', 'sheet-title');
  const back = button(head, '‹', closeMenu, 'back');
  back.ariaLabel = back.title = bubble ? '返回浮窗' : '返回对话';
  add(head, 'strong', '模型与思考强度');
  const reload = button(head, '↻', () => load(), 'reload');
  reload.ariaLabel = reload.title = '刷新模型列表';
  const tabs = add(sheet, 'div', '', 'services');
  const names = {codex:'Codex', antigravity:'Antigravity'};
  const tabsByName = {};
  for (const key of Object.keys(names)) {
    const tab = button(tabs, '', () => {
      if (service === key) return;
      service = key;
      drawList();
      const source = current.picker[key];
      if (!source.models.length && !source.loading) load();
    });
    tab.id = 'service-' + key;
    add(tab, 'i', '', 'engine-mark '+key);
    add(tab, 'span', names[key] + (key === 'antigravity' ? ' · 仅对话' : ''));
    tabsByName[key] = tab;
  }
  const list = section('modelList', sheet);
  list.role = 'group';
  list.ariaLabel = '可用模型';
  const tiers = section('tiers', sheet);
  const control = createEffortControl(sheet, head, tiers, value => post({kind:'appearance',value}));
  const foot = add(sheet, 'div', '', 'sheet-foot');
  const note = add(foot, 'span');
  note.role = 'status';
  const apply = button(foot, '应用', e => {
    if (e?.detail > 1 || apply.disabled || !chosen[service]) return;
    apply.disabled = true;
    post({kind:'selectModel',route:current.route,action:current.action,choice:chosen[service]});
  }, 'apply');
  apply.id = 'applyModel';
  let current, service, chosen, fingerprint;
  function closeMenu() { post({kind:'picker', open:false}); }
  function load() {
    if (!reload.disabled) post({kind:'models', provider:service});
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
  function drawList() {
    const catalog = current.picker[service];
    for (const [key, tab] of Object.entries(tabsByName)) tab.ariaPressed = String(service === key);
    reload.disabled = !!catalog.loading;
    apply.disabled = true;
    tiers.hidden = true;
    list.replaceChildren();
    list.scrollTop = 0;
    const across = !bubble && names[service] !== current.provider;
    const scope = service === 'antigravity' ? '仅对话' : current.access?.next ? '目录写入、联网' : '只读、禁网';
    note.textContent = current.picker.warning || scope + (across ?
      ' · 下次发送会带上近期问答' : ' · 下一条消息生效');
    apply.textContent = across ? '切换并续聊' : '应用';
    if (catalog.loading || !catalog.models.length) {
      const box = add(list, 'div', '', 'model-empty');
      add(box, 'i', '', 'engine-mark '+service);
      add(box, 'strong', catalog.loading ? '正在读取模型…' : catalog.error || '暂时没有可用模型');
      if (!catalog.loading) {
        if (catalog.login) {
          const login = button(box, '登录 Antigravity ↗', () => {
            login.disabled = true;
            post({kind:'loginAgy'});
          }, 'link');
          login.id = 'loginAgy';
        } else button(box, '重新读取', load, 'link');
      }
      return;
    }
    const options = catalog.models;
    const selected = options.find(m => m.id === chosen[service]?.model) ||
      options.find(m => m.preferred) || options[0];
    function select(m) {
      const prior = chosen[service];
      const effort = prior?.model === m.id && m.efforts.includes(prior.effort) ? prior.effort : m.default;
      chosen[service] = {provider:service, model:m.id, effort:effort || ''};
      buttons.forEach((b,i) => { b.ariaPressed = String(options[i] === m); });
      control.draw(m, chosen[service]);
      tiers.hidden = false;
      apply.disabled = !!current.picker.locked;
    }
    const buttons = options.map(m => {
      const b = button(list, '', () => select(m), 'model-item');
      add(b, 'span', m.name);
      if (m.preferred && service === 'codex') add(b, 'small', '默认');
      b.title = m.id;
      return b;
    });
    presses(buttons);
    select(selected);
    buttons[options.indexOf(selected)].scrollIntoView?.({block:'nearest'});
  }
  if (bubble) window.addEventListener('blur', () => {
    if (last?.editing) post({kind:'blur'});
  });
  return s => {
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
    current = s;
    sheet.hidden = !active;
    control.setStyle(s.appearance);
    if (bubble) {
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
      if (s.editing && !s.question && (!last?.editing || last?.picking || last?.question)) input.focus();
      return;
    }
    if (entering) {
      service = source;
      chosen = selected ? {[source]:{...selected}} : {};
    }
    const key = JSON.stringify([p,s.action,s.route]);
    if (entering || key !== fingerprint) {
      fingerprint = key;
      drawList();
      if (entering && dialog) tabsByName[service].focus();
      if (entering && !p[source].models.length && !p[source].loading && !p[source].error) load();
    } else if (chosen[service] && p[service].models.length && !p[service].loading) {
      apply.disabled = false;
    }
  };
}
const renderPicker = createPicker();

receive(s => {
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
  if (bubble && s.picker) {
    document.body.className = 'bubble enabled' + (s.editing ? ' editing' : '') + (s.picking && !s.picker.locked && !s.question ? ' picking' : '');
  }
  const preview = bubble && Array.isArray(s.recent) && !s.editing && !s.picking && !s.question;
  if (bubble) {
    $('open').hidden = !!s.previewOnly;
    renderRecent(s, preview);
  }
  $('title').textContent = $('title').title = preview && s.recent.length ? '最近对话' : s.title || '雪栖 · dodo';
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
  const capability = s.provider === 'Antigravity' ? '仅对话' : s.policyBlocked ? '权限待核验' :
    s.access?.current ? '目录写入、联网' : '只读、禁网';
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
  renderUsage(s.limits, s.limitsStale, s.ready, s.provider, s.tokens);
  renderPicker(s);
  collaboration?.render(s);
  if (!bubble && s.focusChat) {
    sidebar.className = '';
    drawers.ariaExpanded = 'false';
    follow();
    if (!s.question && !s.delegation) input.focus();
  }
  last = {...s};
  updateAction();
  if (bubble) {
    send.ariaLabel = send.title = send.textContent;
    if (!s.editing) send.disabled = true;
  }
  if ((!bubble || s.editing) && following) follow();
});
progress.hidden = question.hidden = error.hidden = true;
updateAction();
post({kind:'ready'});
