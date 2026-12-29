// Run the local page scripts with a WebView message channel and a minimal DOM.
// No browser, CLI, account or network is needed.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

const source = name => readFileSync(new URL('../view/' + name, import.meta.url), 'utf8');
const bundle = source('bridge.js').replace(/^export /gm, '') + '\n' +
  source('effort.js').replace(/^export /gm, '') + '\n' +
  source('delegate.js').replace(/^export /gm, '') + '\n' +
  source('composer.js').replace(/^export /gm, '') + '\n' +
  source('bot.js').replace(/^import .*;$/gm, '');

function page(bubble = false, clock = {}) {
  const ids = new Map(), events = [];
  class Element {
    constructor(tag) {
      this.tag = tag;
      this.children = [];
      this.style = { setProperty() {} };
      this.value = '';
      this.disabled = this.hidden = false;
      this.scrollTop = 0;
      this.clientHeight = this.scrollHeight = 300;
    }
    set id(id) { ids.set(id, this); }
    setAttribute(name, value) { this[name === 'class' ? 'className' : name] = value; }
    append(...nodes) {
      for (const node of nodes) {
        this.children = this.children.filter(child => child !== node);
        this.children.push(node);
      }
    }
    contains(node) { return this === node || this.children.some(child => child.contains(node)); }
    cloneNode() { return new Element(this.tag); }
    setPointerCapture(id) { this.captured = id; }
    hasPointerCapture(id) { return this.captured === id; }
    replaceChildren(...nodes) { this.children = nodes; }
    querySelectorAll(tag) {
      return this.children.flatMap(el => [
        ...(el.tag === tag ? [el] : []), ...el.querySelectorAll(tag),
      ]);
    }
    focus() { document.activeElement = this; }
    getBoundingClientRect() { return {top:570,right:525}; }
    showModal() { this.open = true; }
    close() { this.open = false; }
    click(detail = 1) { if (!this.disabled) this.onclick?.({ detail }); }
  }
  const $ = id => ids.get(id);
  const body = new Element('body'), header = new Element('header');
  body.classList = { contains: name => name === (bubble ? 'bubble' : 'chat') };
  header.append(new Element('img'));
  for (const id of ['title', 'close']) {
    const el = new Element(id === 'close' ? 'button' : 'div');
    el.id = id;
    header.append(el);
  }
  body.append(header);
  const document = {
    body, createElement: tag => new Element(tag), getElementById: $,
    createElementNS: (_, tag) => new Element(tag),
    querySelector: tag => body.querySelectorAll(tag)[0],
  };
  const webview = {
    postMessage: raw => events.push(JSON.parse(raw)),
    addEventListener(type, fn) { if (type === 'message') this.receive = fn; },
  };
  const window = { addEventListener() {}, chrome: { webview } };
  class ResizeObserver { observe() {} }
  const context = { window, document, performance, ResizeObserver, innerHeight:680, innerWidth:640, ...clock };
  runInNewContext(bundle, context);
  assert.deepEqual(events.shift(), { kind: 'ready' });
  const render = (extra = {}) => {
    const state = { ready: true, busy: false, status: '就绪', messages: [], cwd: 'test', ...extra };
    webview.receive({ data: JSON.stringify(state) });
    assert.deepEqual(events.filter(e => e.kind === 'error'), []);
  };
  const input = body.querySelectorAll('textarea')[0];
  return { $, events, document, input, render, settings:context.createEffortSettings };
}
function enter(el, extra = {}) {
  el.onkeydown({ key: 'Enter', preventDefault() {}, ...extra });
}
const busy = { busy: true, canStop: true, status: '执行中' };
const question = { key: 12, text: 'Choose', options: [{ label: ' A ' }, { label: 'B' }] };

test('IME, Shift+Enter, Escape and duplicate send/stop', () => {
  const { $, events, input, document, render } = page();
  render();
  input.value = ' 你好 ';
  input.oninput();
  enter(input, { isComposing: true });
  enter(input, { keyCode: 229 });
  enter(input, { shiftKey: true });
  assert.equal(events.length, 0);
  enter(input);
  enter(input);
  assert.equal(events.length, 1);
  const sent = events.shift();
  assert.ok(sent.token && sent.kind === 'send' && sent.text === '你好');
  render(busy);
  assert.equal(input.value, ' 你好 ');
  render({ ...busy, accepted: sent.token });
  assert.equal(input.value, '');
  enter(input);
  $('send').click();
  $('send').click();
  render({ ...busy, canStop: false });
  $('send').click();
  document.onkeydown({ key: 'Escape', isComposing: true });
  document.onkeydown({ key: 'Escape', keyCode: 229 });
  document.onkeydown({ key: 'Escape' });
  assert.deepEqual(events, [{ kind: 'stop' }, { kind: 'hide' }]);
});

test('a held stop cannot become send or interrupt a different turn on release', () => {
  const { $, events, input, document, render } = page();
  input.value = 'unsent';
  render({ ...busy, action:7 });
  const send = $('send');
  send.onpointerdown({ button:0 });
  render({ action:7 });
  send.click(1);
  assert.equal(document.activeElement, input);
  assert.equal(input.value, 'unsent');
  render({ ...busy, action:8 });
  send.onkeydown({ key:' ' });
  render({ ...busy, action:9 });
  send.click(0);
  assert.deepEqual(events, []);
  send.onpointerdown({ button:0 });
  send.click(1);
  assert.deepEqual(events, [{ kind:'stop', action:9 }]);
});

test('new prompts need a separate choice in chat and bubble even if the click counter resets', () => {
  for (const tip of [false,true]) {
    const { $, events, render } = page(tip);
    const option = () => $('question').querySelectorAll('button')[0];
    render({ ...busy, question });
    const press = { detail:1, clientX:12, clientY:40, timeStamp:100 };
    option().onclick(press);
    render({ ...busy, question:{ ...question, key:13 } });
    option().click(2);
    option().onclick({ ...press, timeStamp:240 });
    assert.deepEqual(events, [{ kind:'answer', key:12, text:' A ' }]);
    assert.equal(option().disabled, false);
    option().click(0);
    assert.deepEqual(events[1], { kind:'answer', key:13, text:' A ' });
  }
});

test('policy changes withdraw readonly claims and keep the unsent draft', () => {
  const { $, input, events, render } = page();
  input.value = 'local draft';
  render({ ready:false, canNew:true, error:'会话设置已变更', policyBlocked:true });
  enter(input);
  assert.deepEqual(events, []);
  assert.equal(input.value, 'local draft');
  assert.equal($('composer').querySelectorAll('span').find(el => el.className === 'path').textContent, '目录与权限待确认');
  assert.equal($('send').textContent, '重连');
  assert.equal($('new').disabled, false);
});

test('recovery requires a choice and keeps the unsent draft until a confirmed new turn', () => {
  const { $, events, input, render } = page();
  render();
  input.value = '保留这条草稿';
  input.oninput();
  enter(input);
  render({ ...busy, status:'发送中' });
  render({ ready:false, error:'未确认只读策略', canNew:false });
  assert.equal(input.value, '保留这条草稿');
  assert.equal($('new').disabled, true);
  $('send').click();
  render({ ready:false, error:'恢复超时', canNew:true });
  enter(input);
  assert.equal($('send').textContent, '重连');
  assert.equal($('new').disabled, false);
  $('new').click();
  render({ canNew:true });
  assert.equal(input.value, '保留这条草稿');
  enter(input);
  assert.deepEqual(events.map(e => e.kind), ['send', 'retry', 'new', 'send']);
  render({ ...busy, accepted:events.at(-1).token });
  assert.equal(input.value, '');
});

test('recovery, connecting and active turns do not offer a sample or send on Enter', () => {
  const { $, events, input, render } = page();
  assert.ok($('new').disabled);
  render({ ready:false, canNew:true, status:'未恢复会话', error:'恢复超时' });
  assert.equal($('new').disabled, false);
  assert.match($('stream').querySelectorAll('h2')[0].textContent, /恢复/);
  assert.equal($('stream').querySelectorAll('button').length, 0);
  input.value = '保留草稿';
  input.oninput();
  enter(input);
  $('send').click();
  render({ ready:false, canNew:false, status:'连接 Codex…' });
  assert.equal($('send').disabled, true);
  assert.equal($('new').disabled, true);
  enter(input);
  render({ ...busy, canNew:false, question });
  assert.equal($('stream').querySelectorAll('button').length, 0);
  assert.equal($('new').disabled, true);
  assert.equal($('send').textContent, '停止');
  enter(input);
  assert.deepEqual(events, [{kind:'retry'}]);
  assert.equal(input.value, '保留草稿');
  render({ ready:true, canNew:true });
  assert.equal($('stream').querySelectorAll('button').length, 0);
  assert.equal($('sample'),undefined);
});

test('a double-click on reconnect or stop cannot send a draft as the action changes', () => {
  for (const [initial, kind] of [[{ready:false, canNew:true, error:'超时'}, 'retry'], [busy, 'stop']]) {
    const { $, events, input, render, document } = page();
    render(initial);
    input.value = '稍后再发';
    input.oninput();
    $('send').click();
    render();
    $('send').focus();
    $('send').click(2);
    assert.equal(document.activeElement, input);
    assert.deepEqual(events, [{kind}]);
    assert.equal(input.value, '稍后再发');
    $('send').click(0);
    assert.equal(events[1].kind, 'send');
    render({ ...busy, accepted:events[1].token });
    $('send').click(2);
    assert.equal(events.length, 2);
  }
});

test('editing while awaiting acceptance preserves a new draft and prevents duplicate sends', () => {
  const { $, events, input, render } = page();
  render();
  input.value = 'first';
  input.oninput();
  enter(input);
  input.value = 'second';
  input.oninput();
  enter(input);
  $('new').click();
  assert.equal(events.length, 1);
  assert.equal($('send').disabled, true);
  assert.ok($('new').disabled);
  render({ ...busy, accepted:events[0].token });
  assert.equal(input.value, 'second');
  render();
  assert.equal($('send').disabled, false);
  assert.equal($('new').disabled, false);
});

test('recovery failure and stale usage are independent in chat and popup', () => {
  for (const tip of [false, true]) {
    const { $, render } = page(tip);
    const limits = {primary:{usedPercent:31,windowDurationMins:300},secondary:{usedPercent:72,windowDurationMins:10080}};
    render({ ready:false, canNew:true, error:'恢复失败', limits, limitsStale:true });
    assert.match($('usage').querySelectorAll('span')[0].textContent, /缓存/);
    assert.equal($('usage').querySelectorAll('button').length, 0);
    assert.deepEqual($('usage').querySelectorAll('meter').map(e => e.value), [31,72]);
    render({ ready:false, canNew:false, limits:null });
    assert.equal($('usage').querySelectorAll('meter').length, 0);
    render({ ...busy, canNew:false, limits, limitsStale:true });
    assert.equal($('usage').querySelectorAll('button').length, tip ? 0 : 1);
    assert.doesNotMatch($('usage').querySelectorAll('span')[0].textContent, /失败/);
  }
});

test('a rejected send or an older acknowledgement never clears an identical new draft', () => {
  const { events, input, render } = page();
  const messages = [{ role: 'user', text: 'same' }];
  render({ messages });
  input.value = 'same';
  input.oninput();
  enter(input);
  const first = events.shift();
  render({ messages, error: 'failed' });
  assert.equal(input.value, 'same');
  enter(input);
  const retry = events.shift();
  assert.notEqual(first.token, retry.token);
  render({ ...busy, messages, accepted: first.token });
  assert.equal(input.value, 'same');
  input.oninput();
  render({ ...busy, messages, accepted: retry.token });
  assert.equal(input.value, 'same');
});

test('popup sends the exact option once and unlocks a rejected same-key answer', () => {
  const { $, events, render } = page(true);
  render({ ...busy, question, messages: [{ role: 'bot', text: 'private' }] });
  assert.equal($('stream').children.length, 0);
  assert.equal($('question').querySelectorAll('input').length, 0);
  const option = $('question').querySelectorAll('button')[0];
  option.click();
  option.click();
  assert.deepEqual(events, [{ kind: 'answer', key: 12, text: ' A ' }]);
  render({ ...busy, question });
  assert.equal(option.disabled, false);
  render({ ...busy, question: { ...question, key: 13 } });
  option.click();
  assert.equal(events.length, 1);
  render();
  assert.ok($('question').hidden);
});

test('custom answers preserve IME composition, submit once, and survive progress updates', () => {
  const { $, events, render } = page();
  render({ ...busy, question });
  const custom = $('question').querySelectorAll('input')[0];
  custom.value = ' other ';
  render({ ...busy, question, activity: 'update' });
  assert.equal($('question').querySelectorAll('input')[0], custom);
  enter(custom, { isComposing: true });
  enter(custom, { keyCode: 229 });
  enter(custom, { shiftKey: true });
  assert.equal(events.length, 0);
  enter(custom);
  enter(custom);
  assert.deepEqual(events, [{ kind: 'answer', key: 12, text: 'other' }]);
});

test('no permission request can be answered as a choice', () => {
  for (const bubble of [true, false]) {
    const { $, render } = page(bubble);
    render({ ...busy, question: { ...question, approval: true } });
    assert.equal($('question').querySelectorAll('button').length, 0);
    assert.equal($('question').querySelectorAll('input').length, 0);
  }
});

test('active plans, interrupted work, real limit windows, stale refresh and retry', () => {
  const { $, events, render } = page();
  const plan = [{ step: 'A', status: 'completed' }, { step: 'B', status: 'inProgress' }];
  render({ ...busy, plan });
  assert.match($('progress').children[0].textContent, /1\/2.*B/);
  assert.equal($('usage').querySelectorAll('meter').length, 0);
  $('usage').querySelectorAll('button')[0].click();
  assert.equal(events.pop().kind, 'refresh');
  render({ status: '已停止', plan, limitsStale: true, limits: {
    primary: { usedPercent: 0, windowDurationMins: 300 },
    secondary: { usedPercent: 76, windowDurationMins: 10080, resetsAt: 1800000000 },
  } });
  assert.equal($('progress').hidden, true);
  assert.deepEqual($('usage').querySelectorAll('meter').map(e => e.value), [0, 76]);
  assert.match($('usage').querySelectorAll('span')[0].textContent, /缓存/);
  assert.match($('usage').querySelectorAll('span').at(-1).textContent, /每周.*76%/);
  render({ ready: false, error: 'offline' });
  $('send').click();
  assert.equal(events.pop().kind, 'retry');
});

test('welcome has no sample or quota message, and Enter repeats are ignored', () => {
  const { $, events, input, document, render } = page();
  render();
  assert.equal(document.activeElement, input);
  assert.ok($('send').disabled);
  assert.equal($('sample'),undefined);
  assert.equal($('stream').querySelectorAll('small').length,0);
  input.value = 'draft';
  input.oninput();
  enter(input, { repeat:true });
  assert.equal(input.value, 'draft');
  assert.equal(events.length, 0);
  enter(input);
  render();
  assert.ok($('send').disabled);
  assert.equal(events.length, 1);
  render({ ...busy, accepted: events[0].token });
  assert.equal(input.value, '');
});

test('cancelling before turn acceptance makes the unchanged draft sendable again', () => {
  const { $, events, input, render } = page();
  render();
  input.value = 'draft';
  input.oninput();
  enter(input);
  render({ ...busy, status:'发送中' });
  $('send').click();
  render({ status:'已停止' });
  assert.equal(input.value, 'draft');
  assert.equal($('send').disabled, false);
  enter(input);
  assert.deepEqual(events.map(e => e.kind), ['send', 'stop', 'send']);
  assert.notEqual(events[0].token, events[2].token);
});

test('new conversation waits for a fresh action even when usage updates arrive first', () => {
  const { $, input, events, render, document } = page();
  render({ action:8 });
  input.value = '留到新对话';
  input.oninput();
  $('new').click();
  enter(input);
  render({ action:8, limits:{ primary:{ usedPercent:5 } } });
  $('new').click();
  enter(input);
  assert.deepEqual(events, [{kind:'new'}]);
  assert.equal(document.activeElement, input);
  render({ action:9 });
  assert.equal(input.value, '留到新对话');
  assert.equal($('send').disabled, false);
  enter(input);
  assert.equal(events[1].action, 9);
  render({ ...busy, action:10, accepted:events[1].token });
  assert.equal(input.value, '');
});

test('a stale send releases its lock but keeps the draft after the host switches actions', () => {
  const { $, input, events, render } = page();
  render({ action:8 });
  input.value = '保留';
  input.oninput();
  enter(input);
  render({ action:9 });
  assert.equal(input.value, '保留');
  assert.equal($('new').disabled, false);
  enter(input);
  assert.deepEqual(events.map(e => e.action), [8, 9]);
  assert.notEqual(events[0].token, events[1].token);
});

test('failed switch allows retry without submitting the draft to the previous conversation', () => {
  const { $, input, events, render } = page();
  render({ action:8 });
  input.value = '草稿';
  input.oninput();
  $('new').click();
  render({ action:8, error:'无法写入会话记录' });
  assert.equal(input.value, '草稿');
  assert.equal($('new').disabled, false);
  $('new').click();
  render({ action:9, ready:false, canNew:false, status:'连接 Codex…' });
  enter(input);
  render({ action:10 });
  assert.equal(input.value, '草稿');
  assert.deepEqual(events, [{kind:'new'}, {kind:'new'}]);
  assert.equal($('send').disabled, false);
});

test('policy changes and activity checks do not report a failed resume', () => {
  const { $, render } = page();
  render({ ready:false, canNew:true, policyBlocked:true, error:'设置已变更' });
  assert.match($('stream').querySelectorAll('h2')[0].textContent, /权限/);
  render({ ready:false, canNew:false, status:'正在核对会话状态' });
  assert.equal($('stream').querySelectorAll('h2')[0].textContent, '正在核对会话状态');
  assert.equal($('send').textContent, '核对中');
  assert.equal($('send').disabled, true);
  render({ ready:false, canNew:false, status:'连接 Codex…' });
  assert.equal($('send').textContent, '连接中');
});

test('answer receipts are literal text, distinct from assistant replies', () => {
  const { $, render } = page();
  render({ messages:[{role:'hint', text:'选择 → **A**'}] });
  assert.equal($('stream').children[0].className, 'hint');
  assert.equal($('stream').children[0].textContent, '选择 → **A**');
  assert.equal($('stream').querySelectorAll('b').length, 0);
});

test('arrow keys move focus without answering, custom input and IME retain control', () => {
  const { $, events, input, document, render } = page();
  render();
  input.value = 'draft';
  input.oninput();
  render({ ...busy, question });
  assert.equal(document.activeElement, input);
  const [first, second] = $('question').querySelectorAll('button');
  first.focus();
  first.onkeydown({ key:'ArrowDown', isComposing:true });
  assert.equal(document.activeElement, first);
  first.onkeydown({ key:'ArrowUp', preventDefault() {} });
  assert.equal(document.activeElement, second);
  second.onkeydown({ key:'Home', preventDefault() {} });
  assert.equal(document.activeElement, first);
  const custom = $('question').querySelectorAll('input')[0];
  custom.focus();
  custom.value = 'answer';
  enter(custom, { repeat:true });
  assert.equal(events.length, 0);
  render(busy);
  assert.equal(document.activeElement, input);
  assert.equal(input.value, 'draft');
});

test('streaming preserves earlier nodes, plain text safety and a scrolled-up reader', () => {
  const { $, events, render } = page();
  const first = {role:'user', text:'<img src=x onerror=alert(1)>'};
  const second = {role:'bot', text:'**重点** 和 `code`\n\n```js\n<script>x</script>\n```'};
  render({ ...busy, messages:[first, second] });
  const stream = $('stream');
  const old = stream.children[0];
  assert.equal(old.textContent, first.text);
  assert.equal(stream.querySelectorAll('img').length, 0);
  assert.equal(stream.querySelectorAll('strong')[0].textContent, '重点');
  assert.equal(stream.querySelectorAll('code')[0].textContent, 'code');
  assert.equal(stream.querySelectorAll('pre')[0].textContent, '<script>x</script>');
  stream.scrollHeight = 900;
  stream.scrollTop = 30;
  stream.onscroll();
  render({ ...busy, messages:[first, {role:'bot',text:'updated'}] });
  assert.equal(stream.children[0], old);
  assert.equal(stream.scrollTop, 30);
  assert.equal($('latest').hidden, false);
  $('latest').click();
  assert.equal(stream.scrollTop, 900);
  assert.equal(events.length, 0);
});

test('plan expansion and usage controls survive stream updates and stay separate from quota', () => {
  const plan = [{ step:'A', status:'completed' }, { step:'B', status:'inProgress' }];
  const { $, render } = page();
  render({ ...busy, plan });
  const toggle = $('progress').children[0];
  toggle.click();
  const refresh = $('usage').querySelectorAll('button')[0];
  render({ ...busy, plan, messages:[{role:'bot',text:'delta'}] });
  assert.equal($('progress').children[0], toggle);
  assert.equal(toggle.ariaExpanded, 'true');
  assert.equal($('usage').querySelectorAll('button')[0], refresh);
  const tip = page(true);
  tip.render({ ...busy, plan });
  const bar = tip.$('progress').querySelectorAll('progress')[0];
  assert.equal(bar.value, 1);
  assert.equal(bar.max, 2);
  assert.equal(tip.$('usage').querySelectorAll('meter').length, 0);
  tip.render({ ...busy, plan, question });
  assert.equal(tip.$('progress').querySelectorAll('progress').length, 0);
});

const modelState = () => ({
  provider:'Codex', action:5, route:0, editing:true, picking:true, picker:{
    codex:{models:[
      {id:'first',name:'First',default:'low',efforts:['low','high'],preferred:true},
      {id:'second',name:'Second',default:'medium',efforts:['medium']},
    ]},
    antigravity:{models:[{id:'single',name:'Fixed',default:'',efforts:[]}]},
    pi:{checked:['demo/one'],models:[{id:'demo/one',name:'Demo',default:'high',efforts:['low','high']}]},
    selected:null, locked:false,
  },
});
test('chat picker only browses tabs, preserves the draft and commits effort without Apply',()=>{
  const { $, render, events, input, document }=page();
  const s={...modelState(),editing:false};
  const closed={...s,picking:false,picker:{selected:null,locked:false}};
  render(closed);
  assert.ok(!$('modelTrigger').hidden && !input.hidden && !$('composer').hidden);
  const row=$('composer').children.find(el=>el.className==='row');
  assert.equal(row.children.at(-2),$('modelTrigger'));
  assert.equal(row.children.at(-1),$('send'));
  assert.ok(row.querySelectorAll('small').every(el=>el.hidden));
  assert.equal($('prompt'),undefined);
  input.value='draft';input.oninput();
  $('modelTrigger').click();
  assert.deepEqual(events.shift(),{kind:'picker',open:true});
  render(s);
  const dialog=document.querySelector('dialog');
  assert.ok(dialog.open && !$('modelSheet').hidden);
  assert.equal($('applyModel'),undefined);
  assert.equal($('effortSettings'),undefined);
  assert.ok(!$('modelSheet').children.some(el=>['sheet-foot','sheet-title'].includes(el.className)));
  $('service-antigravity').click();
  assert.ok($('tiers').hidden);
  enter(input);
  document.onkeydown({key:'Escape'});
  assert.deepEqual(events.splice(0),[{kind:'picker',open:false}]);
  render(closed);
  assert.ok(!dialog.open && document.activeElement===input);
  assert.equal(input.value,'draft');
  render(s);
  assert.equal($('modelList').children[0].ariaPressed,'true');
  $('tiers').querySelectorAll('button')[1].click();
  assert.equal($('tiers').querySelectorAll('small')[0].textContent,'High');
  const choice={provider:'codex',model:'first',effort:'high'};
  assert.deepEqual(events.shift(),{kind:'selectModel',route:0,action:5,choice});
  const edited={...s,route:1,picker:{...s.picker,selected:choice,name:'First'}};
  const tier=$('tiers').querySelectorAll('button')[1];
  render(edited);
  assert.ok(dialog.open && !$('modelSheet').hidden);
  assert.equal($('tiers').querySelectorAll('button')[1],tier);
  $('modelList').children[0].click();
  assert.deepEqual(events.shift(),{kind:'picker',open:false});
  render({...closed,route:1,picker:{selected:choice,name:'First',locked:false}});
  assert.match($('modelTrigger').title,/First.*High/);
  assert.equal(events.length,0);
  enter(input);
  const sent=events.shift();
  assert.equal(sent.route,1);
  assert.equal(sent.text,'draft');
  render({...closed,...busy,picker:{locked:true}});
  assert.ok($('modelTrigger').disabled && !dialog.open);
});
test('hover shows only user queries and workspace names without opening a second editor', () => {
  const { $, render, events, input, document } = page(true);
  const recent = [{user:'第一问',workspace:'雪栖'}, {user:'<img src=x>',workspace:null}, {user:'第三问',workspace:'xueqi'}];
  const s = {...modelState(), ...busy, picking:false, editing:false, previewOnly:true, recent,
    limits:{primary:{usedPercent:15},secondary:{usedPercent:60}}};
  input.value = '未发送的草稿';
  render(s);
  assert.ok($('composer').hidden && $('open').hidden && $('progress').hidden);
  assert.ok(document.querySelector('header').hidden);
  assert.equal($('title').textContent, '');
  assert.equal(document.activeElement, undefined);
  assert.deepEqual($('usage').querySelectorAll('meter').map(m => m.value), [85]);
  assert.deepEqual($('recent').querySelectorAll('span').map(n => n.textContent),
    ['第一问','<img src=x>','第三问']);
  assert.deepEqual($('recent').querySelectorAll('small').map(n => n.textContent), ['雪栖','无项目','xueqi']);
  assert.equal($('recent').querySelectorAll('b').length,0);
  assert.equal($('recent').querySelectorAll('img').length, 0);
  render({...s, recent:[{user:'第三问',workspace:'xueqi'}], provider:'Pi', tokens:42});
  assert.equal($('recent').children.length, 1);
  assert.match($('usage').querySelectorAll('span')[0].textContent, /42 tokens/);
  render({...s, busy:false, recent:[], limits:null});
  assert.ok($('recent').hidden && !$('progress').hidden);
  assert.equal($('recent').children.length, 0);
  assert.match($('usage').querySelectorAll('span')[0].textContent, /暂不可用/);
  assert.deepEqual(events, []);
  render({...s, previewOnly:false});
  assert.ok(!$('composer').hidden && !$('open').hidden && !$('recent').hidden);
  assert.ok($('composer').contains($('open')) && $('composer').contains($('close')));
  $('prompt').click();
  assert.deepEqual(events.shift(), {kind:'compose'});
  render({...s, previewOnly:false, editing:true, messages:[{role:'user',text:'完整提问'}]});
  assert.ok(!document.querySelector('header').hidden && document.querySelector('header').contains($('open')));
  assert.ok($('recent').hidden && !$('composer').hidden);
  assert.equal($('stream').children[0].textContent, '完整提问');
  assert.equal(input.value, '未发送的草稿');
  render({...s, previewOnly:false, question});
  assert.ok($('recent').hidden && !$('question').hidden);
  assert.deepEqual(events, []);
});
test('recent rows open exactly the selected chat, even with the workbench visible', () => {
  const { $, render, events } = page(true);
  const recent = [{id:3,user:'同名'}, {id:1,user:'同名'}];
  const state = {...modelState(),chatId:3,editing:false,picking:false,recent};
  const rows = () => $('recent').querySelectorAll('button');
  render({...state,previewOnly:true});
  const stale = rows()[1];
  stale.click();
  assert.deepEqual(events.shift(),{kind:'openRecent',id:1,route:0,action:5});
  render({...state,...busy,action:6});
  stale.click();
  rows()[1].click();
  assert.deepEqual(events,[]);
  rows()[0].click(0);
  assert.deepEqual(events.shift(),{kind:'openRecent',id:3,route:0,action:6});
  render({...state,route:1,action:7});
  rows()[1].click();
  assert.deepEqual(events.shift(),{kind:'openRecent',id:1,route:1,action:7});
});

test('opening a recent chat focuses the latest reply and isolates unsent workbench drafts', () => {
  const { $, render, input, events, document } = page();
  const messages = [{role:'user',text:'同名'}, {role:'bot',text:'回复'}];
  render({chatId:1,route:2,action:1,messages});
  input.value = '第一条草稿';
  input.oninput();
  const stream = $('stream');
  stream.scrollHeight = 950;
  stream.scrollTop = 20;
  stream.onscroll();
  $('workspace').focus();
  render({chatId:4,route:5,action:2,focusChat:true,messages});
  assert.equal(input.value,'');
  assert.equal(document.activeElement,input);
  assert.equal(stream.scrollTop,950);
  input.value = '第二条草稿';
  input.oninput();
  render({chatId:1,route:6,action:3,focusChat:true,messages});
  assert.equal(input.value,'第一条草稿');
  assert.deepEqual(events,[]);
  enter(input);
  assert.equal(events[0].route,6);
  assert.equal(events[0].text,'第一条草稿');
});

test('hover wave prefers the weekly limit, preserves the toggle and flags low remaining quota', () => {
  const { $, render, events } = page(true);
  const s = {...modelState(), editing:false, picking:false, recent:[], previewOnly:true,
    limitsStale:true, limits:{planLabel:'Pro 200',primary:{usedPercent:6,windowDurationMins:300},
      secondary:{usedPercent:90,windowDurationMins:10080}}};
  render(s);
  const usage = $('usage');
  const values = () => usage.querySelectorAll('meter').map(m => [m.ariaLabel, m.value]);
  const fill = () => usage.querySelectorAll('div').find(d => d.className.startsWith('quota-fill'));
  assert.deepEqual(values(), [['每周剩余百分比',10]]);
  assert.equal(usage.querySelectorAll('span')[0].textContent,'ChatGPT Pro 200');
  assert.equal(usage.querySelectorAll('small')[0].textContent,'缓存');
  assert.equal(usage.querySelectorAll('svg').length,2);
  assert.ok(usage.querySelectorAll('div').some(d => d.className === 'quota-bar low'));
  const [toggle] = usage.querySelectorAll('button');
  assert.equal(toggle.textContent,'10%');
  assert.equal(fill().style.width,'10%');
  toggle.click();
  assert.equal(toggle.textContent,'已用 90%');
  assert.equal(fill().style.width,'90%');
  assert.deepEqual(values(), [['每周已用百分比',90]]);
  render({...s, recent:[{user:'hi',bot:null}]});
  assert.equal(usage.querySelectorAll('button')[0],toggle);
  render({...s, limitsStale:false, limits:{secondary:{usedPercent:100,windowDurationMins:60}}});
  assert.deepEqual(values(), [['1 小时已用百分比',100]]);
  assert.equal(usage.querySelectorAll('small').length,0);
  assert.equal(usage.querySelectorAll('span').length,0);
  assert.equal(fill().className,'quota-fill end');
  usage.querySelectorAll('button')[0].click();
  assert.deepEqual(values(), [['1 小时剩余百分比',0]]);
  assert.equal(fill().style.width,'0%');
  assert.equal(fill().className,'quota-fill end');
  render({...s, limits:{primary:{usedPercent:0,windowDurationMins:30}}});
  assert.deepEqual(values(), [['30 分钟剩余百分比',100]]);
  assert.deepEqual(events,[]);
});
test('hover reset countdown stops when hidden and resumes on an identical snapshot', () => {
  const reset = 1900000000;
  let now = reset * 1000 - (6*24+17)*3600000 - 2000;
  let timer;
  const { $, render, events } = page(true, {
    Date: class extends Date { static now() { return now; } },
    setTimeout(fn, delay) { assert.equal(timer, undefined); timer = {fn, delay}; return 1; },
    clearTimeout(id) { assert.equal(id, 1); timer = undefined; },
  });
  const s = {...modelState(), editing:false, picking:false, recent:[],
    limits:{primary:{usedPercent:36,windowDurationMins:10080,resetsAt:reset}}};
  const countdown = () => $('usage').querySelectorAll('button').find(b => b.className === 'quota-reset');
  render(s);
  assert.equal(countdown().textContent,'6 天 17 小时');
  assert.match(countdown().title,/重置/);
  assert.equal(timer.delay,2001);
  render({kind:'tipHidden'});
  assert.equal(timer,undefined);
  assert.equal($('usage').children.length,0);
  now = reset*1000 - 3725000;
  render(s);
  assert.equal(countdown().textContent,'1 小时 2 分钟');
  const tick = () => { const fn = timer.fn; timer = undefined; fn(); };
  now = reset*1000 - 30000;
  tick();
  assert.equal(countdown().textContent,'不足 1 分钟');
  now = reset*1000;
  tick();
  assert.equal(countdown().textContent,'等待刷新');
  assert.equal(timer,undefined);
  now -= 90000;
  render({...s,limitsStale:true});
  assert.ok(timer);
  render({...s,provider:'Pi',tokens:null});
  assert.equal(timer,undefined);
  assert.deepEqual(events,[]);
});
test('hover refresh queries both values once, including when the workbench is visible', () => {
  for (const previewOnly of [false, true]) {
    const timers = new Map();
    const { $, render, events } = page(true, {
      setTimeout(fn, delay) { timers.set(fn, delay); return fn; },
      clearTimeout(fn) { timers.delete(fn); },
    });
    const now = Math.floor(Date.now()/1000);
    const s = {...modelState(), editing:false, picking:false, recent:[], previewOnly,
      limitsRefreshing:false, limits:{secondary:{usedPercent:36,windowDurationMins:10080,resetsAt:now+91000}}};
    const usage = $('usage');
    const reset = () => usage.querySelectorAll('button').find(b => b.className.startsWith('quota-reset'));
    const result = () => usage.querySelectorAll('small').find(n => n.className === 'quota-result');
    const refresh = () => {
      reset().click();
      reset().click();
      assert.deepEqual(events.splice(0), [{kind:'refresh', route:0, action:5}]);
      render({...s, limitsRefreshing:true});
      assert.ok(reset().disabled && reset().className.includes('refreshing'));
      assert.equal(reset().textContent,'刷新中…');
      reset().click();
      assert.deepEqual(events,[]);
    };
    render(s);
    const oldTitle = reset().title;
    assert.equal(reset().textContent,'1 天 1 小时');
    refresh();
    s.limits.secondary = {usedPercent:42,windowDurationMins:10080,resetsAt:now+190000};
    render(s);
    assert.equal(usage.querySelectorAll('meter')[0].value,58);
    assert.equal(reset().textContent,'2 天 4 小时');
    assert.notEqual(reset().title,oldTitle);
    assert.equal(result().textContent,'已更新');
    refresh();
    render(s);
    assert.equal(result().textContent,'已是最新');
    refresh();
    render({...s, limitsStale:true});
    assert.equal(result().textContent,'未更新，可重试');
    assert.ok(!reset().disabled);
    assert.equal(usage.querySelectorAll('meter')[0].value,58);
    refresh();
    render({kind:'tipHidden'});
    assert.equal(timers.size,0);
    render(s);
    assert.equal(result(),undefined);
    reset().click();
    assert.deepEqual(events.shift(), {kind:'refresh', route:0, action:5});
    render({...s,action:6});
    assert.ok(!reset().disabled && !result());
    render({...s,ready:false});
    reset().click();
    assert.deepEqual(events,[]);
    render({...s, limits:null});
    assert.equal(reset().textContent,'刷新额度');
    refresh();
    render({...s, provider:'Pi',tokens:10});
    assert.equal(reset(),undefined);
    assert.equal(timers.size,0);
  }
});
test('hover hides missing Pi usage without affecting the editor, notifications or other services', () => {
  const { $, render, events } = page(true);
  const s = {...modelState(), editing:false, picking:false, recent:[{user:'hi',bot:'ok'}],provider:'Pi'};
  const usage = $('usage');
  render({...s,tokens:42});
  assert.ok(!usage.hidden);
  render({...s,tokens:null});
  assert.ok(usage.hidden && !usage.children.length && !$('recent').hidden);
  render({...s,provider:'Antigravity',tokens:0});
  assert.ok(!usage.hidden);
  assert.match(usage.querySelectorAll('span')[0].textContent,/0 tokens/);
  render({...s,provider:'Antigravity'});
  assert.ok(usage.hidden);
  render({...s,editing:true,tokens:7});
  assert.ok(!usage.hidden);
  assert.match(usage.children[0].textContent,/7 tokens/);
  render({...s,recent:undefined,tokens:9});
  assert.match(usage.children[0].textContent,/9 tokens/);
  assert.deepEqual(events,[]);
});
test('bubble commits an explicit model click, keeps the picker open and supports fixed models',()=>{
  const { $, render, events }=page(true);
  const s=modelState();
  render(s);
  $('modelList').children[1].click();
  $('modelList').children[1].click();
  const choice={provider:'codex',model:'second',effort:'medium'};
  assert.deepEqual(events.splice(0),[{kind:'selectModel',route:0,action:5,choice}]);
  render({...s,route:1,picker:{...s.picker,selected:choice}});
  assert.equal($('tiers').querySelectorAll('button').length,1);
  $('service-antigravity').click();
  assert.ok($('tiers').hidden);
  assert.equal(events.length,0);
  $('modelList').children[0].click();
  const fixed={provider:'antigravity',model:'single',effort:''};
  assert.deepEqual(events.splice(0),[{kind:'selectModel',route:1,action:5,choice:fixed}]);
  render({...s,route:2,provider:'Antigravity',picker:{...s.picker,selected:fixed}});
  assert.equal($('tiers').querySelectorAll('button').length,0);
  assert.ok(!$('tiers').hidden && !$('modelSheet').hidden);
  $('modelList').children[0].click();
  assert.deepEqual(events,[{kind:'picker',open:false}]);
});
test('appearance settings preview is independent of the actual selection in both windows',()=>{
  const { $, render, events, document, settings }=page();
  const tip=page(true);
  const s=modelState();
  s.picker.selected={provider:'codex',model:'first',effort:'high'};
  const panel=document.createElement('div'), label=document.createElement('small'), changes=[];
  const prefs=settings(panel,label,v=>changes.push({...v}));
  prefs.setStyle({style:'wave',glow:true,chinese:false});
  prefs.show(true);
  panel.querySelectorAll('button')[0].click();
  assert.equal(changes.length,0);
  for(const style of ['slider','spectrum','capsule','classic','wave']){
    $('effortStyle-'+style).click();
    const appearance=changes.shift();
    assert.deepEqual(appearance,{style,glow:true,chinese:false});
    render({...s,appearance});tip.render({...s,appearance});
    for (const get of [$,tip.$]) {
      assert.ok(get('tiers').className.includes('effort-'+style));
      assert.equal(get('tiers').querySelectorAll('small')[0].textContent,'High');
    }
  }
  assert.equal(label.textContent,'谐波脉冲');
  $('effortGlow').click();
  assert.equal(changes.shift().glow,false);
  $('effortChinese').click();
  const appearance=changes.shift();
  assert.deepEqual(appearance,{style:'wave',glow:false,chinese:true});
  render({...s,appearance});
  assert.equal($('tiers').querySelectorAll('small')[0].textContent,'高');
  assert.equal(panel.querySelectorAll('small')[0].textContent,'低');
  assert.doesNotMatch($('tiers').className,/ lit/);
  prefs.setStyle({style:'classic',glow:true,chinese:false});
  assert.equal(label.textContent,'经典分段');
  assert.equal($('effortChinese').ariaChecked,'false');
  assert.equal($('effortGlow').ariaChecked,'true');
  assert.equal(changes.length+events.length+tip.events.length,0);
});
for (const provider of ['Codex','Antigravity']) test(provider+' collaboration asks before sending and keeps edited text',()=>{
  const { $, render, events, input }=page();
  const s={provider,action:2,route:1,canCollaborate:true};
  render(s);
  $('collaborate').click();
  input.value='ask for help';input.oninput();
  enter(input);
  const send=events.shift();
  assert.equal(send.collaborate,true);
  const target=provider==='Codex'?'pi':'codex';
  const models=modelState().picker[target].models;
  const d={id:4,name:target,target,task:'task',models,checked:models.map(m=>m.id)};
  const pending={...s,...busy,action:3,accepted:send.token,delegation:d};
  render(pending);
  assert.ok($('delegateReview').open);
  assert.equal(events.length,0);
  $('delegateText').value='   '; $('delegateText').oninput();
  assert.ok($('delegateApprove').disabled);
  $('delegateText').value='edited';$('delegateText').oninput();
  render({...pending,delegation:{...d,loading:true}});
  assert.ok($('delegateApprove').disabled);
  render(pending);
  $('delegateApprove').click();
  $('delegateApprove').click();
  assert.deepEqual(events.splice(0),[{kind:'delegate',id:4,decision:'approve',action:3,route:1,
    choice:{provider:target,model:models[0].id,effort:models[0].default},text:'edited'}]);
  render({...s,action:4});
  assert.ok(!$('delegateReview').open);
  input.value='plain';input.oninput();enter(input);
  assert.equal(events.shift().collaborate,undefined);
});
for (const bubble of [true,false]) test(`${bubble?'bubble':'chat'} keeps draft across providers while usage and next send follow the selected route`,()=>{
  const { $, events, input, render }=page(bubble);
  const s={...modelState(),picking:false};
  render(s);
  input.value='Codex draft';input.oninput();
  render({...s,provider:'Antigravity',route:1,tokens:7});
  assert.equal(input.value,'Codex draft');
  assert.match($('usage').children[0].textContent,/7 tokens/);
  input.value='AG draft';input.oninput();
  enter(input);
  const v=events.shift();
  assert.equal(v.route,1);
  assert.equal(v.text,'AG draft');
  render({...s,route:2});
  assert.equal(input.value,'AG draft');
  assert.doesNotMatch($('usage').children[0].textContent,/7 tokens/);
});
test('locked and sign-in states cannot apply a model',()=>{
  const { $, events, render }=page(true);
  const s=modelState();
  render({...s,...busy,picker:{...s.picker,locked:true}});
  assert.ok($('modelTrigger').disabled && $('modelSheet').hidden);
  render({...s,picker:{...s.picker,antigravity:{models:[],login:true,error:'Sign in'}}});
  $('service-antigravity').click();
  assert.deepEqual(events.shift(),{kind:'models',provider:'antigravity'});
  assert.ok($('tiers').hidden);
  $('loginAgy').click();
  assert.deepEqual(events.shift(),{kind:'loginAgy'});
});

test('cross-harness selection keeps visible answers, draft, and updates the very next send',()=>{
  const { $, render, input, events }=page();
  const messages=[{role:'user',text:'question'},{role:'bot',text:'earlier reply'}];
  const s={...modelState(),messages,editing:false,picking:false};
  s.picker.antigravity.handoff=true;
  render(s);
  input.value='continue'; input.oninput();
  $('modelTrigger').click();
  assert.deepEqual(events.shift(),{kind:'picker',open:true});
  render({...s,picking:true});
  $('service-antigravity').click();
  assert.equal(events.length,0);
  $('modelList').children[0].click();
  assert.ok(!$('modelConfirm').hidden);
  $('cancelSwitch').click();
  assert.ok($('modelConfirm').hidden);
  assert.equal(events.length,0);
  $('modelList').children[0].click();
  render({...s,picking:true,limits:{primary:{usedPercent:15}}});
  assert.ok(!$('modelConfirm').hidden);
  pointer($('confirmSwitch'),1000);
  pointer($('confirmSwitch'),2000);
  const v=events.shift();
  assert.equal(v.confirmed,true);
  assert.equal(v.choice.provider,'antigravity');
  render({...s,provider:'Antigravity',route:1,action:9,picker:{selected:v.choice,name:'Fixed',locked:false},
    messages:messages.map(m=>({...m,source:'Codex'}))});
  assert.equal($('stream').children.length,2);
  assert.equal($('stream').children[1].children[0].textContent,'dodo · Codex');
  assert.equal(input.value,'continue');
  assert.equal(events.length,0);
  enter(input);
  const next=events.shift();
  assert.equal(next.route,1);
  assert.equal(next.action,9);
  assert.equal(next.text,'continue');
});

const permit = {key:21, summary:'执行 echo ok', detail:'echo ok', accept:true, decline:true};
const findButton = (box, text) => box.querySelectorAll('button').find(b => b.textContent === text);
function pointer(b, timeStamp, x = 20) {
  b.onpointerdown({button:0, isPrimary:true});
  b.onclick({detail:1, clientX:x, clientY:30, timeStamp});
}

test('approval is one-shot and bound to the press, even across redraws', () => {
  for (const tip of [false,true]) {
    const { $, events, document, render } = page(tip);
    const show = key => render({...busy,route:8,action:3,approval:{...permit,key}});
    const allow = () => findButton($('question'), '仅允许本次');
    show(21);
    const first = allow();
    assert.notEqual(document.activeElement, first);
    first.onpointerdown({button:0});
    show(22);
    first.click();
    allow().click();
    assert.equal(events.length, 0);
    pointer(allow(),100);
    show(22);
    assert.ok(allow().disabled);
    assert.deepEqual(events.shift(), {kind:'decideApproval',route:8,action:3,key:22,decision:'accept'});
    show(23);
    pointer(allow(),599,26);
    enter(allow(),{repeat:true});
    allow().click(0);
    enter(allow(),{isComposing:true});
    allow().click(0);
    assert.equal(events.length, 0);
    enter(allow());
    allow().click(0);
    assert.equal(events.shift().key,23);
    show(24);
    const b = findButton($('question'), '拒绝');
    pointer(b,600,26);
    assert.equal(events.shift().decision,'decline');
  }
});

test('bubble exposes long choices in full and cannot approve a detailed request', () => {
  const { $, render, events } = page(true);
  render({...busy, approval:{...permit,review:true}});
  assert.equal(findButton($('question'),'仅允许本次'), undefined);
  findButton($('question'),'在工作台查看 ↗').click();
  assert.deepEqual(events.shift(),{kind:'open',approvalKey:permit.key});
  const chat = page();
  chat.render({reviewChanged:true});
  assert.match(chat.$('error').textContent,/审批已处理或已变化/);
  const options = Array.from({length:7}, (_,i) => ({label:i+'x'.repeat(7999)}));
  render({...busy,question:{...question,options}});
  const buttons = $('question').querySelectorAll('button');
  assert.equal(buttons.length,8);
  assert.match(buttons.at(-1).textContent,/工作台/);
  assert.equal(buttons[6].children[1].textContent,options[6].label);
  buttons[6].click();
  assert.equal(events.shift().text,options[6].label);
});

test('only a confirmed workspace choice carries the native revision, never a path', () => {
  const { $, render, events, document } = page();
  const access = {path:'test',canGrant:true,revision:2,confirmation:19,verified:false};
  const snapshot = {provider:'Codex',route:3,action:7,access};
  render(snapshot);
  const panel = $('workspace');
  findButton(panel,'授权目录写入和联网').click();
  const grant = findButton(panel,'确认记录授权');
  assert.notEqual(document.activeElement,grant);
  assert.equal(events.length,0);
  pointer(grant,1000);
  assert.deepEqual(events.shift(),{kind:'grantWorkspace',revision:2,confirmation:19,route:3,action:7});
  render({...snapshot,...busy,access:{...access,confirmation:20,canStop:true,saved:true}});
  pointer(grant,2000);
  assert.equal(events.length,0);
  findButton(panel,'仅撤销').click();
  findButton(panel,'撤销并停止本轮').click();
  assert.deepEqual(events.splice(0).map(e=>e.mode),['nextTurn','stopCurrent']);
  render({...snapshot,access:{...access,retry:true}});
  findButton(panel,'重试保存撤销').click();
  assert.equal(events.shift().mode,'retry');
  const tip = page(true);
  tip.render(snapshot);
  assert.equal(tip.$('workspace'),undefined);
});

test('chat sends only attachment IDs, preserves files on failure and hides them on other providers', () => {
  const { $, render, events, input } = page();
  const s = {provider:'Codex',route:1,action:4,attachments:{items:[],loading:false}};
  render(s);
  $('addFile').click();
  assert.equal(events.length,0);
  $('addPhotos').click();
  assert.deepEqual(events.shift(),{kind:'chooseFiles',route:1,action:4});
  render({...s,attachments:{...s.attachments,loading:true}});
  assert.ok($('send').disabled && $('addFile').disabled);
  s.attachments.items.push({name:'<test>.md',id:7,size:3});
  render(s);
  const chip = findButton($('composer'),'<test>.md  ×');
  chip.click();
  assert.deepEqual(events.shift(),{kind:'removeFile',id:7,route:1,action:4});
  enter(input);
  const sent = events.shift();
  assert.deepEqual(sent,{kind:'send',route:1,action:4,text:'',token:sent.token,attachments:[7]});
  render({...s,error:'rejected'});
  assert.equal($('send').disabled,false);
  render({provider:'Antigravity',route:2,action:1});
  assert.ok(!$('addFile').hidden && !$('mode') && $('access').hidden);
  $('addFile').click();
  assert.ok($('addPhotos').disabled && !$('delegateAgent').disabled);
  assert.ok($('send').disabled);
  assert.equal(findButton($('composer'),'<test>.md  ×'),undefined);
});

test('permission selection is session-bound and only confirmed receipts set the badge', () => {
  const { $, render, events } = page();
  const s = {provider:'Codex',route:2,action:4,planMode:false,
    access:{mode:'standard',path:'/project',verified:false,next:false,revision:1,confirmation:'scope',canGrant:true}};
  const pop = $('toolPop');
  render(s);
  $('access').click();
  assert.ok(findButton(pop,'完全访问').disabled);
  assert.ok(findButton(pop,'自动审查').disabled);
  s.access = {...s.access,sessionCli:true,verified:false,next:false};
  render(s);
  $('access').click();
  findButton(pop,'完全访问').click();
  findButton(pop,'取消').click();
  assert.equal(events.length,0);
  $('access').click();
  findButton(pop,'完全访问').click();
  const stale = findButton(pop,'确认完全访问');
  render({...s,action:5});
  pointer(stale,200);
  assert.equal(events.length,0);
  $('access').click();
  findButton(pop,'完全访问').click();
  pointer(findButton(pop,'确认完全访问'),1000);
  assert.deepEqual(events.shift(),{kind:'sessionAccess',mode:'full',route:2,action:5,revision:1,confirmation:'scope',confirmed:true});
  assert.doesNotMatch($('access').title,/完全访问/);
  render({...s,action:6,access:{...s.access,mode:'full',current:true}});
  assert.match($('access').title,/完全访问/);
  assert.equal($('mode'),undefined);
  assert.equal(events.length,0);
});

test('branch, quota and context follow each snapshot and Escape closes one layer at a time', () => {
  const { $, render, events, document } = page();
  const s = {provider:'Codex',zoomed:true,cwd:'/project/foo',project:'/project/foo',
    git:{branch:'main',behind:1,diff:{added:6,removed:4,count:1,files:[{path:'f',lines:[6,4]}]},other:['new'],untracked:1},
    usage:{context:{used:86,size:100},speed:{tokens:84,seconds:2}},
    limits:{primary:{usedPercent:21,windowDurationMins:300},secondary:{usedPercent:9,windowDurationMins:10080}}};
  render(s);
  assert.match($('stats').title,/42 tok\/s.*剩余 7 天 91%.*上下文已用 86%/);
  $('stats').click();
  findButton($('toolPop'),'状态栏显示已用额度').click();
  assert.match($('stats').title,/7 天 已用 9%/);
  assert.match($('branch').title,/main.*\+6.*−4.*↓1/);
  $('branch').click();
  assert.ok($('toolPop').querySelectorAll('small').some(n=>n.textContent==='new'));
  document.onkeydown({key:'Escape'});
  assert.equal(events.length,0);
  document.onkeydown({key:'Escape'});
  assert.deepEqual(events.shift(),{kind:'zoom'});
  render({cwd:'/other'});
  assert.ok($('stats').hidden && $('branch').hidden);
  document.onkeydown({key:'Escape'});
  $('minimize').click();
  assert.deepEqual(events,[{kind:'hide'},{kind:'minimize'}]);
});

test('fixed and single effort models cannot change the effort; keyboard uses real model tiers', () => {
  const { $, render, events } = page();
  const s = modelState();
  render(s);
  const tiers = () => $('tiers').querySelectorAll('button');
  tiers()[0].onkeydown({key:'End',preventDefault() {}});
  assert.equal(tiers()[1].ariaPressed,'true');
  const selected=events.shift().choice;
  assert.equal(selected.effort,'high');
  render({...s,route:1,picker:{...s.picker,selected}});
  $('modelList').children[1].click();
  render({...s,route:2,picker:{...s.picker,selected:events.shift().choice}});
  assert.equal(tiers().length,1);
  assert.equal(tiers()[0].disabled,true);
  $('service-antigravity').click();
  assert.ok($('tiers').hidden);
});

test('no project ignores the executable directory, stale Git, and system icons',()=>{
  const { $,events,render }=page();
  const state={provider:'Codex',action:9,route:3,cwd:'/app/xueqi',platform:'macos',git:{branch:'main'}};
  render(state);
  assert.equal($('project').children.at(-1).textContent,'无项目');
  assert.equal($('project').querySelectorAll('i').length,1);
  assert.ok($('branch').hidden);
  $('project').click();
  findButton($('toolPop'),'选择项目文件夹…').click();
  assert.deepEqual(events.shift(),{kind:'chooseProject',confirmed:true,action:9,route:3});
  render({...state,project:'/personal/notes',git:null});
  assert.equal($('project').children.at(-1).textContent,'notes');
  assert.ok($('branch').hidden);
  render({...state,project:'/work/aurora'});
  assert.ok(!$('branch').hidden);
  render({...state,project:null});
  assert.ok($('branch').hidden);
});

test('plus groups seven actions and keeps folder references separate from project selection',()=>{
  const { $,events,render,document,input }=page();
  render({provider:'Codex',route:1,action:4,attachments:{items:[]}});
  $('addFile').click();
  const actions=['addPhotos','addFolder','addArtifact','capturePage','mentionFile','showCommands','delegateAgent'];
  assert.deepEqual($('toolPop').children[0].querySelectorAll('button'),actions.map($));
  assert.ok($('capturePage').disabled);
  $('addFolder').click();
  assert.deepEqual(events.shift(),{kind:'chooseFolder',route:1,action:4});
  document.onkeydown({target:input,key:'u',metaKey:true,preventDefault(){}});
  assert.equal(events.shift().kind,'chooseFiles');
  document.onkeydown({target:input,key:'/',preventDefault(){}});
  assert.ok(findButton($('toolPop'),'/project　当前项目'));
  assert.equal(events.length,0);
});

for (const target of ['codex','pi']) test('direct assignment requires a separate confirmation for '+target,()=>{
  const { $,events,render,input }=page();
  const state={provider:'Codex',route:1,action:4,attachments:{items:[]},canCollaborate:true};
  render(state);
  input.value='review this'; input.oninput();
  $('addFile').click();$('delegateAgent').click();
  assert.equal($('assign-antigravity'),undefined);
  $('assign-'+target).click();
  assert.deepEqual(events.shift(),{kind:'startDelegate',provider:target,route:1,action:4});
  const models=modelState().picker[target].models;
  render({...state,...busy,delegation:{id:5,target,name:target,direct:true,models,checked:models.map(m=>m.id)}});
  assert.equal($('delegateText').value,'review this');
  assert.equal(events.length,0);
  $('delegateText').value='edited text';$('delegateText').oninput();
  $('delegateApprove').click();$('delegateApprove').click();
  assert.deepEqual(events.splice(0),[{kind:'delegate',id:5,decision:'approve',route:1,action:4,text:'edited text',
    choice:{provider:target,model:models[0].id,effort:models[0].default}}]);
  assert.equal(input.value,'review this');
});

test('Pi queries thinking levels only for the selected model and never sends on selection',()=>{
  const { $,events,render }=page();
  const state=modelState();
  state.picker.pi.checked=[];
  render(state);$('service-pi').click();
  assert.deepEqual(events,[]);
  $('modelList').children[0].click();
  assert.deepEqual(events.shift(),{kind:'piLevels',model:'demo/one'});
  assert.ok($('tiers').hidden && !$('modelNotice').hidden);
  state.picker.pi.checked=['demo/one'];
  render(state);
  assert.deepEqual(events.splice(0),[{kind:'selectModel',route:0,action:5,choice:{provider:'pi',model:'demo/one',effort:'high'}}]);
});

test('effort drag only commits on release and restores the original level on cancellation',()=>{
  const { $,render,events }=page();
  const s=modelState();
  s.picker.selected={provider:'codex',model:'first',effort:'low'};
  render(s);
  const track=$('tiers').children[1], stops=track.querySelectorAll('button');
  stops.forEach((b,i)=>b.getBoundingClientRect=()=>({left:i*50,right:(i+1)*50,width:50}));
  const start={button:0,isPrimary:true,pointerId:3,clientX:12};
  for (const finish of ['onpointercancel','onlostpointercapture','onpointerup']) {
    track.onpointerdown(start);
    track.onpointermove({...start,clientX:87});
    track.onpointerup({...start,pointerId:4});
    assert.equal(stops[1].ariaPressed,'true');
    assert.deepEqual(events,[]);
    track[finish](start);
    track.onlostpointercapture(start);
    assert.equal(stops[1].ariaPressed,String(finish==='onpointerup'));
  }
  assert.deepEqual(events,[{kind:'selectModel',action:5,route:0,choice:{...s.picker.selected,effort:'high'}}]);
});

test('fast effort keys keep focus and commit the latest level with the acknowledged route',()=>{
  const { $,render,events,document }=page();
  const s=modelState();
  s.picker.codex.models[0].efforts=['low','medium','high','xhigh'];
  s.picker.selected={provider:'codex',model:'first',effort:'low'};
  render(s);
  const stops=()=>$('tiers').querySelectorAll('button');
  const last=stops()[3];
  for(const b of stops().slice(0,3)) b.onkeydown({key:'ArrowRight',preventDefault(){}});
  const first=events.shift();
  assert.equal(first.choice.effort,'medium');
  assert.deepEqual(events,[]);
  render({...s,route:1,picker:{...s.picker,selected:first.choice}});
  assert.equal(stops()[3]===last && last===document.activeElement && last.ariaPressed==='true',true);
  const final={...s.picker.selected,effort:'xhigh'};
  assert.deepEqual(events.splice(0),[{kind:'selectModel',route:1,action:5,choice:final}]);
  render({...s,route:2,picker:{...s.picker,selected:final}});
  assert.equal(stops()[3]===document.activeElement,true);
  assert.deepEqual(events,[]);
});

test('an empty catalog can retry or close even in the bubble, with no model write',()=>{
  const { $,render,events,document }=page(true);
  const s=modelState();
  s.picker.codex={models:[],error:'暂时无法读取'};
  render(s);
  assert.ok($('tiers').hidden);
  assert.deepEqual(events,[]);
  findButton($('modelList'),'重新读取').click();
  assert.deepEqual(events.shift(),{kind:'models',provider:'codex'});
  s.picker.codex.loading=true;
  render(s);
  document.onkeydown({key:'Escape'});
  assert.deepEqual(events,[{kind:'picker',open:false}]);
});

test('a failed save restores the prior effort, shows the error and permits a retry',()=>{
  const { $,render,events }=page(true);
  const s=modelState();
  s.picker.selected={provider:'codex',model:'first',effort:'low'};
  render(s);
  const stops=()=>$('tiers').querySelectorAll('button');
  stops()[1].click();
  const original=events.shift();
  render({...s,picker:{...s.picker,warning:'保存失败，仍使用原来的模型'}});
  assert.equal(stops()[0].ariaPressed,'true');
  assert.ok(!$('modelNotice').hidden && !$('modelSheet').hidden);
  stops()[1].click();
  assert.deepEqual(events.splice(0),[original]);
  render({...s,route:1,picker:{...s.picker,selected:original.choice}});
  assert.ok($('modelNotice').hidden && stops()[1].ariaPressed==='true');
});

test('late Pi levels never commit a superseded click or a tab that was left',()=>{
  for (const back of [false,true]) {
    const { $,render,events }=page();
    const s=modelState(), pi=s.picker.pi;
    pi.models.push({...pi.models[0],id:'demo/two',name:'Other'});
    render(s);
    $('service-pi').click();
    $('modelList').children[1].click();
    assert.deepEqual(events.shift(),{kind:'piLevels',model:'demo/two'});
    if (back) $('service-codex').click();
    else {
      $('modelList').children[0].click();
      assert.equal(events.shift().choice.model,'demo/one');
    }
    pi.checked.push('demo/two');
    render(s);
    assert.deepEqual(events,[]);
  }
});

test('Escape dismisses the handoff first and a stale confirmation cannot select a model',()=>{
  const { $,render,events,document }=page();
  const s=modelState();
  s.picker.antigravity.handoff=true;
  render(s);
  $('service-antigravity').click();
  const row=$('modelList').children[0];
  row.click();
  const stale=$('confirmSwitch');
  document.onkeydown({key:'Escape'});
  assert.ok($('modelConfirm').hidden && !$('modelSheet').hidden && document.activeElement===row);
  row.click();
  pointer(stale,500);
  assert.deepEqual(events,[]);
  render({...s,action:6});
  pointer($('confirmSwitch'),1000);
  assert.deepEqual(events,[]);
});
