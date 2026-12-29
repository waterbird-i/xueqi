// 工作台共用离线快照。宿主另行核对实际收到的全部选择器指令及顺序。
async function checkPicker(receive, expectReact) {
  const $ = id => document.getElementById(id);
  const input = document.querySelector('#composer textarea');
  const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
  async function until(ready, what) {
    const deadline = performance.now() + 2000;
    while (!ready()) {
      if (performance.now() > deadline) throw Error('选择器未更新：' + what);
      await frame();
    }
  }
  const key = (node, key, options = {}) =>
    node.dispatchEvent(new KeyboardEvent('keydown', {key, bubbles:true, cancelable:true, ...options}));
  const stops = () => [...$('tiers').querySelectorAll('button')];
  const pressed = node => node?.getAttribute('aria-pressed') === 'true';
  const models = () => [...$('modelList').querySelectorAll('.model-item')];
  const choice = effort => ({provider:'codex', model:'first', effort});
  const picker = {
    locked:false, selected:choice('low'), name:'First',
    codex:{models:[
      {id:'first', name:'First', efforts:['low','medium','high','xhigh'], default:'medium', preferred:true},
      {id:'single', name:'<b>Single</b>', efforts:['low'], default:'low'},
    ]},
    antigravity:{models:[{id:'fixed', name:'Fixed', efforts:[], default:''}], handoff:true},
    pi:{models:[{id:'demo/one', name:'One', efforts:[], default:''}], checked:[]},
  };
  const state = {ready:true, busy:false, provider:'Codex', status:'就绪', messages:[],
    action:5, route:0, picking:false, picker};
  const show = () => receive(JSON.stringify(state));
  const expected = [];
  const select = (choice, extra = {}) =>
    expected.push({kind:'selectModel', action:state.action, route:state.route, choice, ...extra});
  function ack(selected) {
    picker.selected = selected;
    state.route++;
    show();
  }
  show();
  input.value = '保留草稿';
  input.dispatchEvent(new Event('input'));
  $('modelTrigger').click();
  expected.push({kind:'picker', open:true});
  state.picking = true;
  show();
  await until(() => document.activeElement === $('service-codex') && stops().length === 4, '打开并聚焦');
  if ((document.querySelector('#modelSheet .services').dataset.renderer === 'react') !== expectReact ||
      ($('tiers').dataset.renderer === 'react') !== expectReact) throw Error('模型或档位渲染路径不符');
  if (models()[1].textContent !== '<b>Single</b>' || $('modelList').querySelector('b')) throw Error('模型名称被解析');
  key(models()[0], 'End');
  if (document.activeElement !== models()[1]) throw Error('模型键盘导航异常');
  const last = stops()[3];
  const previousModel = models()[1];
  key(stops()[0], 'End', {isComposing:true});
  for (const stop of stops().slice(0, 3)) key(stop, 'ArrowRight');
  select(choice('medium'));
  ack(choice('medium'));
  select(choice('xhigh'));
  ack(choice('xhigh'));
  await until(() => pressed(last) && document.activeElement === last, '连续调档后保留焦点');
  if (last !== stops()[3]) throw Error('回执重建了档位按钮');
  previousModel.click();
  if (previousModel.isConnected) throw Error('新路由沿用了旧模型按钮');
  key(last, 'Home');
  select(choice('low'));
  picker.warning = '保存失败，仍使用原来的模型';
  show();
  await until(() => pressed(stops()[3]) && !$('modelNotice').hidden, '保存失败恢复');
  picker.warning = '';
  for (const style of ['capsule','slider','spectrum','classic','wave']) {
    state.appearance = {style, glow:true, chinese:true};
    show();
    await until(() => $('tiers').classList.contains('effort-' + style) && stops()[3]?.textContent === '超高', style);
    const box = stops()[3].getBoundingClientRect();
    if (!box.width || box.bottom > innerHeight + 1 || box.right > innerWidth + 1) throw Error('档位超出窗口 ' + style);
  }
  models()[1].click();
  const single = {provider:'codex', model:'single', effort:'low'};
  select(single);
  ack(single);
  await until(() => stops().length === 1 && stops()[0].disabled, '单档禁用');
  $('service-pi').click();
  await until(() => models()[0]?.title === 'demo/one', 'Pi 列表');
  models()[0].click();
  expected.push({kind:'piLevels', model:'demo/one'});
  await until(() => !$('modelNotice').hidden && $('tiers').hidden, 'Pi 核验');
  $('service-antigravity').click();
  picker.pi.checked.push('demo/one');
  show();
  await until(() => models()[0]?.title === 'fixed', '忽略迟到的 Pi 回执');
  const fixed = models()[0];
  fixed.click();
  await until(() => document.activeElement === $('cancelSwitch'), '跨服务确认');
  const stale = $('confirmSwitch');
  key(stale, 'Enter');
  key(document.activeElement, 'Escape');
  await until(() => $('modelConfirm').hidden && document.activeElement === fixed, '取消后还焦点');
  fixed.click();
  await until(() => !$('modelConfirm').hidden, '再次确认');
  stale.click();
  const change = $('confirmSwitch');
  change.click();
  if ($('modelConfirm').hidden) throw Error('未经按下就提交了确认');
  key(change, 'Enter');
  change.click();
  const confirmed = {provider:'antigravity', model:'fixed', effort:''};
  select(confirmed, {confirmed:true});
  state.provider = 'Antigravity';
  ack(confirmed);
  await until(() => !$('tiers').hidden && !stops().length && $('modelConfirm').hidden, '固定模型');
  key(document.activeElement, 'Escape');
  expected.push({kind:'picker', open:false});
  state.picking = false;
  show();
  await until(() => !document.querySelector('.model-dialog').open && document.activeElement === input, '关闭并还焦点');
  if (input.value !== '保留草稿' || !$('modelTrigger').textContent.includes('固定')) throw Error('关闭后丢失选择或草稿');

  // 重新进入后目录异常只能触发读取或登录。Pi 只允许核验完成的本次点选落盘。
  $('modelTrigger').click();
  expected.push({kind:'picker', open:true});
  state.picking = true;
  picker.antigravity = {models:[], error:'读取失败'};
  show();
  await until(() => $('modelList').textContent.includes('重新读取'), '空目录');
  $('modelList').querySelector('button').click();
  expected.push({kind:'models', provider:'antigravity'});
  picker.antigravity.loading = true;
  show();
  await until(() => !$('modelList').querySelector('button') && $('tiers').hidden, '加载中不允许选择');
  picker.antigravity = {models:[], error:'需要登录', login:true};
  show();
  await until(() => $('loginAgy'), '登录提示');
  $('loginAgy').click();
  expected.push({kind:'loginAgy'});
  await until(() => $('loginAgy').disabled, '防止重复登录');
  picker.antigravity.error = '登录未完成，请重试';
  show();
  await until(() => $('loginAgy') && !$('loginAgy').disabled, '登录失败后可重试');
  picker.pi.models.push({id:'demo/two', name:'Two', efforts:[], default:''});
  show();
  $('service-pi').click();
  await until(() => models()[1]?.title === 'demo/two', 'Pi 第二个模型');
  models()[1].click();
  expected.push({kind:'piLevels', model:'demo/two'});
  picker.pi.checking = 'demo/two';
  show();
  picker.pi.checking = null;
  picker.pi.checked.push('demo/two');
  picker.pi.models[1] = {...picker.pi.models[1], efforts:['off','high'], default:'high'};
  show();
  const pi = {provider:'pi', model:'demo/two', effort:'high'};
  select(pi);
  state.provider = 'Pi';
  ack(pi);
  await until(() => pressed(models()[1]) && pressed(stops()[1]), 'Pi 档位回填');
  models()[1].click();
  expected.push({kind:'picker', open:false});
  state.picking = false;
  show();
  await until(() => document.activeElement === input && $('modelSheet').hidden, '再次点选收起');
  picker.locked = true;
  show();
  if (!$('modelTrigger').disabled || input.value !== '保留草稿') throw Error('锁定或草稿异常');
  input.value = '';
  input.dispatchEvent(new Event('input'));
  return expected;
}
