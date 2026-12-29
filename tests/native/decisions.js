// 复用输入器测试的离线回送通道。宿主只回送指令，不处理任何审批和目录授权。
async function checkDecisions(receive, expectReact, take) {
  const $ = id => document.getElementById(id);
  const card = $('question'), panel = $('workspace');
  const draft = document.querySelector('#composer textarea');
  const button = (box, label) => [...box.querySelectorAll('button')].find(b => b.textContent === label);
  const check = (ok, what) => { if (!ok) throw Error('待办与权限：'+what); };
  const renderer = el => check(el && (el.dataset.renderer === 'react') === expectReact, '渲染路径不符');
  const key = (el, key, extra = {}) => el.dispatchEvent(new KeyboardEvent('keydown',
    {key, bubbles:true, cancelable:true, ...extra}));
  const down = el => el.dispatchEvent(new PointerEvent('pointerdown',{button:0,isPrimary:true,bubbles:true}));
  function press(el, x, time) {
    down(el);
    const event = new MouseEvent('click',{detail:1,clientX:x,clientY:30,bubbles:true});
    Object.defineProperty(event,'timeStamp',{value:time});
    el.dispatchEvent(event);
  }
  const route = {route:51,action:3};
  const state = {...route,provider:'Codex',ready:true,busy:true,canStop:true,messages:[],status:'等待'};
  const show = extra => receive(JSON.stringify({...state,...extra}));
  const options = Array.from({length:7}, (_,i) => ({label:i+'x'.repeat(7999)}));
  options[0] = {label:' A ',description:'<b>原文</b>'};
  const question = {key:1,text:'请选择',options};
  draft.value = '主草稿';
  draft.dispatchEvent(new Event('input',{bubbles:true}));
  draft.focus();
  show({question});
  renderer(card.querySelector('.choices'));
  const choices = card.querySelectorAll('.option');
  check(choices.length === 7 && choices[6].textContent.endsWith(options[6].label) &&
    !card.querySelector('b') && document.activeElement === draft, '长选项、文本转义或草稿焦点');
  choices[0].focus();
  key(choices[0],'ArrowUp');
  check(document.activeElement === choices[6], '选项键盘导航');
  key(choices[6],'Home');
  check(document.activeElement === choices[0], '回到第一项');
  choices[0].click();
  choices[0].click();
  await take('answer',{...route,key:1,text:' A '});
  show({question});
  check(!choices[0].disabled, '同题回执没有恢复答题');
  const custom = card.querySelector('input');
  custom.focus();
  custom.value = '   ';
  button(card,'提交').click();
  check(document.activeElement === custom && !choices[0].disabled, '空白答案触发提交');
  custom.value = ' 自定义 ';
  custom.setSelectionRange(1,3);
  show({question,activity:'更新'});
  check(card.querySelector('input') === custom && document.activeElement === custom &&
    custom.selectionStart === 1 && custom.selectionEnd === 3 && custom.maxLength === 2000, '进度更新打断输入');
  for (const flags of [{isComposing:true},{keyCode:229},{repeat:true},{shiftKey:true}]) key(custom,'Enter',flags);
  check(!choices[0].disabled, '输入法或长按回车提交答案');
  key(custom,'Enter');
  key(custom,'Enter');
  await take('answer',{...route,key:1,text:'自定义'});
  show({question:{key:2,text:'补充说明',options:[]}});
  choices[6].click();
  check(document.activeElement === card.querySelector('input'), '追问焦点');
  show({});
  check(document.activeElement === draft && draft.value === '主草稿', '答题后原草稿或焦点丢失');
  show({question:{...question,key:3,approval:true}});
  check(!card.querySelector('button,input'), '普通问题可代答审批');

  const approval = {key:3,summary:'执行测试命令',detail:'<b>详情</b>',accept:true,decline:true};
  const allow = () => button(card,'仅允许本次');
  show({approval:{...approval,review:true}});
  renderer(card.querySelector('.decisions'));
  check(document.activeElement !== allow() && card.querySelector('pre').textContent === approval.detail &&
    !card.querySelector('b'), '审批默认焦点或详情');
  const stale = allow();
  down(stale);
  show({approval:{...approval,key:4}});
  stale.click();
  allow().click();
  down(allow());
  allow().dispatchEvent(new PointerEvent('pointercancel',{bubbles:true}));
  allow().click();
  check(!allow().disabled, '旧按钮或取消的按压触发审批');
  down(allow());
  // 后台 WebView 的 focus()/blur() 可能只改变 activeElement，不派发事件。
  allow().dispatchEvent(new FocusEvent('blur'));
  allow().dispatchEvent(new FocusEvent('focusout',{bubbles:true}));
  allow().click();
  check(!allow().disabled, '失焦后仍可沿用原按压审批');
  press(allow(),20,1000);
  show({approval:{...approval,key:4},activity:'更新'});
  check(allow().disabled && button(card,'拒绝').disabled, '相同审批重复解锁');
  const decision = await take('decideApproval',{...route,key:4,decision:'accept'});
  check(Object.keys(decision).length === 5, '审批指令含多余字段');
  show({approval:{...approval,key:5}});
  press(allow(),26,1499);
  for (const flags of [{repeat:true},{isComposing:true},{keyCode:229},{ctrlKey:true},{metaKey:true},{altKey:true}]) {
    key(allow(),'Enter',flags);
    allow().click();
  }
  check(!allow().disabled, '跨题连击或组合输入误批');
  const decline = button(card,'拒绝');
  key(decline,' ');
  decline.click();
  await take('decideApproval',{...route,key:5,decision:'decline'});
  show({approval:{...approval,key:6,updating:true,accept:false,decline:false}});
  check(!card.querySelector('button') && card.textContent.includes('核对最新状态'), '核对期间仍可审批');
  show({approval:{...approval,key:6,accept:false,reason:'范围不明'},reviewChanged:true});
  check(!allow() && button(card,'拒绝') && card.textContent.includes('范围不明') &&
    $('error').textContent.includes('审批已处理或已变化'), '不可批准或跨窗过期提示');

  const scope = {revision:7,confirmation:'scope-7'};
  const access = {...scope,path:'/示例/<i>目录</i>',canGrant:true,verified:false,mode:'standard',
    history:[{at:1,directory:'demo',change:'grant'},{at:3,directory:'demo',change:'nextTurn'}],
    events:[{at:2,target:'item',event:'待处理',source:'Codex',session:'A',turn:'B',operation:'C'}]};
  const workspace = (patch = {}) => show({busy:false,access:{...access,...patch}});
  workspace();
  check(!$('workspaceToggle') && !$('meta').querySelector('button') && !panel.offsetWidth, '标题栏仍有权限入口或侧栏自行打开');
  const controls = ['new','minimize','zoom','close'].map($);
  const boxes = controls.map(b => b.getBoundingClientRect());
  for (const [i, b] of controls.entries()) {
    const rect = boxes[i], svg = b.querySelector('svg');
    const icon = svg.getBoundingClientRect(), shape = svg.getBBox();
    check(rect.width === 32 && rect.height === 32 && rect.top === boxes[0].top &&
      (!i || rect.left - boxes[i-1].left === 34) &&
      icon.width === 16 && icon.height === 16 && icon.left === rect.left + 8 && icon.top === rect.top + 8 &&
      Math.abs(shape.x + shape.width/2 - 8) < .1 && Math.abs(shape.y + shape.height/2 - 8) < .1 &&
      b.title && b.ariaLabel === b.title && !b.textContent, '窗口按钮未对齐或缺少名称：'+b.id);
  }
  check($('new').title === '新对话' && $('zoom').querySelector('.normal').getBoundingClientRect().width, '新对话或铺满图标');
  for (const [i, kind] of ['new','minimize','zoom','hide'].entries()) {
    controls[i].click();
    await take(kind, i ? {} : route);
  }
  show({busy:false,access,zoomed:true,openWorkspace:true,action:4});
  check($('zoom').title.includes('还原') && $('zoom').querySelector('.restore').getBoundingClientRect().width &&
    !$('zoom').querySelector('.normal').getBoundingClientRect().width, '还原窗口图标');
  show({busy:false,access,zoomed:true,openWorkspace:true,action:4});
  check(document.activeElement === panel && panel.offsetWidth, '设置重复打开侧栏时丢失焦点或误收起');
  workspace();
  renderer(panel.querySelector('.directory-title'));
  check(panel.classList.contains('expanded') && !panel.querySelector('i') &&
    panel.textContent.includes('待处理') && panel.textContent.includes('记录授权'), '权限面板或活动记录');
  const entries = panel.querySelectorAll('.records li');
  check(entries[0].title === 'Codex · 会话 A · 轮次 B · 操作 C' &&
    entries[1].textContent.startsWith('撤销授权') && entries[2].textContent.startsWith('记录授权'), '记录顺序或活动详情');
  const grant = () => button(panel,'授权目录写入和联网');
  workspace({canGrant:false,events:[],history:[]});
  check(grant().disabled && panel.textContent.includes('暂无命令或文件活动') &&
    panel.textContent.includes('暂无目录授权'), '禁用授权或空记录不符');
  workspace({current:true,mode:'full',next:false});
  check(!grant() && panel.querySelector('.scope-line b').textContent === '完全访问' &&
    panel.querySelectorAll('.scope-line b')[1].textContent === '只读、禁网', '当前会话权限与下轮混淆');
  workspace({verified:true});
  grant().click();
  check(!!button(panel,'确认授权'), '已核验目录的二次确认文案');
  button(panel,'取消').click();
  workspace();
  grant().click();
  check(document.activeElement === button(panel,'取消'), '授权应先聚焦取消');
  button(panel,'取消').click();
  grant().click();
  const oldGrant = button(panel,'确认记录授权');
  show({busy:false,access,activity:'刷新'});
  check(button(panel,'确认记录授权') === oldGrant && document.activeElement === button(panel,'取消'),
    '无关刷新重建了授权确认');
  down(oldGrant);
  workspace({confirmation:'scope-8'});
  oldGrant.click();
  check(!oldGrant.isConnected && grant(), '目录确认标识变化后沿用旧确认');
  grant().click();
  const oldRevision = button(panel,'确认记录授权');
  down(oldRevision);
  workspace({revision:8,confirmation:'scope-8'});
  oldRevision.click();
  check(!oldRevision.isConnected && grant(), '目录版本变化后沿用旧确认');
  grant().click();
  const oldRoute = button(panel,'确认记录授权');
  down(oldRoute);
  show({busy:false,access:{...access,revision:8,confirmation:'scope-8'},route:52,action:4});
  oldRoute.click();
  check(!oldRoute.isConnected && grant(), '切换会话后沿用旧确认');
  workspace();
  grant().click();
  press(button(panel,'确认记录授权'),90,2500);
  const packet = await take('grantWorkspace',{...route,...scope});
  check(Object.keys(packet).length === 5, '授权消息夹带路径或额外字段');
  const saved = {...access,saved:true,canStop:true};
  show({access:saved});
  check(panel.textContent.includes('已记录，尚未生效'), '把已保存显示成已生效');
  button(panel,'仅撤销').click();
  await take('revokeWorkspace',{...route,...scope,mode:'nextTurn'});
  button(panel,'撤销并停止本轮').click();
  await take('revokeWorkspace',{...route,...scope,mode:'stopCurrent'});
  workspace({saved:true,verified:true,next:true,mode:'auto'});
  check(panel.textContent.includes('已记住此目录的授权') &&
    panel.querySelectorAll('.scope-line b')[1].textContent === '自动审查', '下轮有效授权未显示');
  button(panel,'撤销授权').click();
  await take('revokeWorkspace',{...route,...scope,mode:'nextTurn'});
  workspace({retry:true,warning:'撤销尚未保存'});
  check(panel.textContent.includes('撤销尚未保存') && !grant(), '撤销失败提示或重试入口不符');
  button(panel,'重试保存撤销').click();
  await take('revokeWorkspace',{...route,...scope,mode:'retry'});
  button(panel,'返回对话').click();
  check(document.activeElement === draft && !panel.offsetWidth, '从设置返回对话时未聚焦草稿');
  workspace({sessionCli:true});
  check(!panel.offsetWidth, '刷新后侧栏自行重开');
  $('access').click();
  button($('toolPop'),'目录与权限 ›').click();
  check(panel.classList.contains('expanded'), '盾牌无法打开目录侧栏');
  key(panel,'Escape');
  check(!panel.classList.contains('expanded') && document.activeElement === $('access'), 'Esc 未返回权限盾牌');
  show({access:saved,delegation:{id:9,target:'pi',name:'Pi',task:'测试',models:[]}});
  button($('delegateReview'),'仅撤销').click();
  await take('revokeWorkspace',{...route,...scope,mode:'nextTurn'});
  show({provider:'Pi',route:52,busy:false});
  check(panel.hidden && $('access').hidden && card.hidden && draft.value === '主草稿', '非 Codex 服务保留权限入口或丢失草稿');
  draft.value = '';
  draft.dispatchEvent(new Event('input',{bubbles:true}));
}
