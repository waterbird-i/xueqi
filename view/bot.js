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
button(header, '打开对话 ↗', () => post({kind:'open'}), 'link').id = 'open';
header.append(close);

const history = section('history');
const stream = section('stream', history);
stream.tabIndex = 0;
stream.role = 'region';
stream.ariaLabel = '对话记录';
const latest = button(history, '↓ 最新消息', follow);
latest.id = 'latest';
latest.hidden = true;
const progress = section('progress');
const error = section('error');
error.role = 'alert';
error.tabIndex = 0;
const question = section('question');
question.role = 'group';
const composer = section('composer');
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
const usage = section('usage');
usage.ariaLabel = 'Codex 订阅用量';
usage.role = 'group';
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
  input.placeholder = ready ? '给 dodo 发消息' : '可以先写草稿';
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
    add(choices, 'small', '只读模式不支持审批');
    return;
  }
  const answer = (text, event) => {
    if (questionKey !== q.key || !text.trim()) return;
    // WebView can restart the click count when a new question replaces
    // the first button. Keep keyboard activation independent of the pointer.
    if (event?.detail > 1) return;
    if (event?.detail && Number.isFinite(event.clientX)) {
      const {clientX:x, clientY:y, timeStamp:time} = event;
      if (lastAnswer && lastAnswer.key !== q.key && time - lastAnswer.time < 500 &&
          Math.hypot(x - lastAnswer.x, y - lastAnswer.y) <= 6) return;
      lastAnswer = {key:q.key, x, y, time};
    }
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
    button(question, '输入其他答案 ↗', () => post({kind:'open'}), 'link');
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

function renderProgress(s) {
  const plan = s.busy || s.plan?.every(p => p.status === 'completed') ? s.plan : null;
  const key = JSON.stringify([plan, s.activity, !!s.question, !!s.error, !!s.editing]);
  if (key === planKey) return;
  planKey = key;
  const hadFocus = progress.contains(document.activeElement);
  const top = progress.scrollTop;
  progress.replaceChildren();
  progress.hidden = !plan?.length && !s.activity && (!bubble || !!s.question || !!s.error);
  if (!plan?.length) {
    expanded = false;
    if (!progress.hidden) add(progress, 'div', s.activity || '拖住头顶移动 · 点击身体对话', 'summary');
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
const collaboration = bubble ? null : createCollaboration(row, input, post, add, button, effortName);
function routed(packet) {
  if (last?.route != null) {
    packet.route = last.route;
    packet.action ??= last.action;
  }
  post(packet);
}
function createPicker() {
  const prompt = bubble && button(composer, '给 dodo 发消息…', () => post({kind:'compose'}), 'prompt');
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
    add(tab, 'span', names[key]);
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
    const across = names[service] !== current.provider;
    note.textContent = current.picker.warning || (across ?
      '留在当前对话，下次发送会带上近期问答' : '当前对话 · 下一条消息生效');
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
      prompt.textContent = input.value ? '继续编辑草稿…' : s.busy ? '查看对话进度…' : '给 dodo 发消息…';
      composer.hidden = active || !!s.question;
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
  if (last && last.provider !== s.provider) {
    // Both harnesses share this composer. Retire only provider-owned controls.
    pending = null; switching = false;
    questionKey = -1; planKey = undefined;
  }
  if (bubble && s.picker) {
    document.body.className = 'bubble enabled' + (s.editing ? ' editing' : '') + (s.picking && !s.picker.locked && !s.question ? ' picking' : '');
  }
  $('title').textContent = $('title').title = s.title || '雪栖 · dodo';
  state.textContent = s.question ? (s.question.options?.length ? '等你选择' : '等你回答') : s.status;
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
  path.textContent = path.title = s.provider === 'Antigravity' ? 'Antigravity · 仅对话' : s.policyBlocked ? '目录与权限待确认' : '只读 · '+s.cwd;
  renderChat(s);
  renderQuestion(s.question);
  error.hidden = !s.error;
  if (s.error !== last?.error) error.textContent = s.error || '';
  renderProgress(s);
  if (bubble && s.editing && !s.activity && !s.plan?.length) progress.hidden = true;
  renderUsage(s.limits, s.limitsStale, s.ready, s.provider, s.tokens);
  renderPicker(s);
  collaboration?.render(s);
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
