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
  source('bot.js').replace(/^import .*;$/gm, '');

function page(bubble = false) {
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
    append(...nodes) {
      for (const node of nodes) {
        this.children = this.children.filter(child => child !== node);
        this.children.push(node);
      }
    }
    contains(node) { return this === node || this.children.some(child => child.contains(node)); }
    cloneNode() { return new Element(this.tag); }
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
    querySelector: tag => body.querySelectorAll(tag)[0],
  };
  const webview = {
    postMessage: raw => events.push(JSON.parse(raw)),
    addEventListener(type, fn) { if (type === 'message') this.receive = fn; },
  };
  const window = { addEventListener() {}, chrome: { webview } };
  class ResizeObserver { observe() {} }
  runInNewContext(bundle, { window, document, performance, ResizeObserver, innerHeight:680, innerWidth:640 });
  assert.deepEqual(events.shift(), { kind: 'ready' });
  const render = (extra = {}) => {
    const state = { ready: true, busy: false, status: '就绪', messages: [], cwd: 'test', ...extra };
    webview.receive({ data: JSON.stringify(state) });
    assert.deepEqual(events.filter(e => e.kind === 'error'), []);
  };
  const input = body.querySelectorAll('textarea')[0];
  return { $, events, document, input, render };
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
  assert.equal($('stream').querySelectorAll('button').length, 1);
  assert.ok($('sample').disabled);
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

test('the sample never sends automatically or replaces a draft, and Enter repeats are ignored', () => {
  const { $, events, input, document, render } = page();
  render();
  assert.equal(document.activeElement, input);
  assert.ok($('send').disabled);
  $('sample').click();
  assert.match(input.value, /dodo_choose/);
  input.value = 'draft';
  input.oninput();
  $('sample').click();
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
    selected:null, locked:false,
  },
});
test('chat picker cancels without changing the draft and routes the next send after apply',()=>{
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
  $('modelList').children[1].click();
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
  $('applyModel').click();
  const choice={provider:'codex',model:'first',effort:'high'};
  assert.deepEqual(events.shift(),{kind:'selectModel',route:0,action:5,choice});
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
test('bubble switches tiers by model and never auto-sends',()=>{
  const { $, render, events }=page(true);
  const s=modelState();
  render(s);
  $('modelList').children[1].click();
  assert.equal($('tiers').querySelectorAll('button').length,1);
  $('applyModel').click();
  assert.deepEqual(events.shift(),{kind:'selectModel',route:0,action:5,choice:{provider:'codex',model:'second',effort:'medium'}});
  $('service-antigravity').click();
  assert.equal($('tiers').querySelectorAll('button').length,0);
  $('applyModel').click();
  assert.deepEqual(events.shift().choice,{provider:'antigravity',model:'single',effort:''});
  assert.equal(events.length,0);
});
test('style preview does not apply a model or change the selected effort',()=>{
  const { $, render, events }=page();
  const s=modelState();
  render(s);
  $('tiers').querySelectorAll('button')[1].click();
  $('effortSettings').click();
  for(const style of ['slider','spectrum','capsule','classic','wave']){
    $('effortStyle-'+style).click();
    assert.deepEqual(events.shift(),{kind:'appearance',value:{style,glow:true,chinese:false}});
    assert.ok($('tiers').className.includes('effort-'+style));
  }
  $('effortGlow').click();
  assert.equal(events.shift().value.glow,false);
  $('effortChinese').click();
  const appearance=events.shift().value;
  render({...s,appearance});
  $('effortDone').click();
  assert.equal($('tiers').querySelectorAll('small')[0].textContent,'高');
  $('applyModel').click();
  assert.deepEqual(events.shift().choice,{provider:'codex',model:'first',effort:'high'});
  assert.equal(events.length,0);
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
  const target=provider==='Codex'?'antigravity':'codex';
  const models=modelState().picker[target].models;
  const d={id:4,name:target,target,task:'task',models};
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
  assert.ok($('applyModel').disabled);
  $('loginAgy').click();
  assert.deepEqual(events.shift(),{kind:'loginAgy'});
});

test('cross-harness selection keeps visible answers, draft, and updates the very next send',()=>{
  const { $, render, input, events }=page();
  const messages=[{role:'user',text:'question'},{role:'bot',text:'earlier reply'}];
  const s={...modelState(),messages,editing:false,picking:false};
  render(s);
  input.value='continue'; input.oninput();
  $('modelTrigger').click();
  assert.deepEqual(events.shift(),{kind:'picker',open:true});
  render({...s,picking:true});
  $('service-antigravity').click();
  assert.equal($('applyModel').textContent,'切换并续聊');
  $('applyModel').click();
  const v=events.shift();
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

test('hover shows one plain text question per chat above the new conversation prompt', () => {
  const { $, render, events, input } = page(true);
  const recent = [{id:1,user:'<img src=x>',workspace:'雪栖'}, {id:2,user:'问答',workspace:null}];
  const s = {...modelState(), editing:false, picking:false, recent};
  render(s);
  assert.deepEqual($('recent').querySelectorAll('span').map(el => el.textContent), ['<img src=x>','问答']);
  assert.equal($('recent').querySelectorAll('img').length, 0);
  assert.equal($('prompt').textContent, '发起新对话…');
  assert.ok($('progress').hidden);
  render({...s, previewOnly:true});
  assert.ok($('composer').hidden && !$('recent').hidden);
  render({...s, editing:true});
  assert.ok($('recent').hidden && !$('composer').hidden);
  assert.equal(input.placeholder, '发起新对话');
  render({...s, question});
  assert.ok($('recent').hidden && !$('question').hidden);
  assert.deepEqual(events, []);
});
