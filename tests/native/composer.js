// 宿主在这段用例内只回送原始指令，不读本机文件、不连接模型。
async function checkComposer(receive, expectReact) {
  const original = window.xqPacket;
  const packets = [];
  window.xqPacket = raw => packets.push(typeof raw === 'string' ? JSON.parse(raw) : raw);
  post({kind:'composerBegin'});
  const $ = id => document.getElementById(id);
  const input = document.querySelector('#composer textarea');
  const send = $('send');
  const files = document.querySelector('#composer .attachments');
  const buttons = () => [...$('toolPop').querySelectorAll('button')];
  const key = (el, key, extra = {}) => el.dispatchEvent(new KeyboardEvent('keydown',
    {key, bubbles:true, cancelable:true, ...extra}));
  const edit = text => {
    input.value = text;
    input.dispatchEvent(new Event('input', {bubbles:true}));
  };
  const state = {ready:true, busy:false, provider:'Codex', status:'就绪', messages:[],
    route:31, action:7, attachments:{items:[]}, project:'/demo', canCollaborate:true};
  const show = (extra = {}) => receive(JSON.stringify({...state,...extra}));
  const check = (ok, what) => { if (!ok) throw Error('输入器：'+what); };
  async function take(kind, fields = {}) {
    const deadline = performance.now() + 2000;
    while (!packets.length && performance.now() < deadline) await new Promise(r => requestAnimationFrame(r));
    const actual = packets.shift();
    const keys = Object.keys(fields);
    check(actual?.kind === kind && keys.every(k => JSON.stringify(actual[k]) === JSON.stringify(fields[k])),
      '期望 '+kind+'，收到 '+JSON.stringify(actual));
    return actual;
  }
  try {
    show();
    for (const el of [input, send, files]) {
      check(el && (el.dataset.renderer === 'react') === expectReact, '渲染路径不符');
    }
    check(input.maxLength === 8000 && send.disabled, '初始字数限制或空白状态');
    input.focus();
    edit('草稿'.repeat(3800));
    check(document.querySelector('#composer .row small').textContent === '7600 / 8000', '字数提示');
    edit('  第一条  ');
    input.setSelectionRange(2, 4);
    show({messages:[{role:'bot', text:'更新'}]});
    check(document.activeElement === input && input.selectionStart === 2 && input.selectionEnd === 4 &&
      input === document.querySelector('#composer textarea'), '更新改变了光标、焦点或输入框');
    for (const flags of [{isComposing:true},{keyCode:229},{repeat:true},{shiftKey:true}]) key(input,'Enter',flags);
    check(!send.disabled, '输入法或换行触发了发送');
    key(input, 'Enter');
    send.click();
    key(input, 'Enter');
    const first = await take('send', {text:'第一条',route:31,action:7});
    check(first.token && send.disabled && !first.attachments, '发送中未锁定');
    edit('后续草稿');
    show({busy:true, canStop:true, accepted:first.token, action:8});
    check(input.value === '后续草稿' && send.textContent === '停止', '回执误清新草稿');
    send.dispatchEvent(new PointerEvent('pointerdown',{button:0,bubbles:true}));
    show({action:9});
    send.click();
    show({action:10,busy:true,canStop:true});
    key(send, ' ');
    show({action:11,busy:true,canStop:true});
    send.click();
    send.click();
    send.click();
    await take('stop', {route:31,action:11});
    show({action:11,busy:true,canStop:false});
    check(send.disabled && send.textContent === '正在停止', '停止中仍可操作');
    show();
    check(input.value === '后续草稿', '停止丢失草稿');

    edit('');
    key(input, 'u', {ctrlKey:true});
    await take('chooseFiles', {route:31, action:7});
    $('addFile').click();
    check(($('addFolder').dataset.renderer === 'react') === expectReact, '附件菜单路径不符');
    $('addFolder').click();
    await take('chooseFolder', {route:31,action:7});
    show({attachments:{items:[],loading:true}});
    check(send.disabled && $('addFile').disabled && files.textContent.includes('读取附件中'), '读取附件时未锁定');
    const items = [{id:9,name:'<b>附件</b>',size:12},{id:3,name:'目录',path:'/demo/代码',size:0}];
    state.attachments = {items};
    show({attachments:{items,error:'读取失败'}});
    check(!files.querySelector('b') && files.textContent.includes('<b>附件</b>'), '附件名未按文本显示');
    files.querySelector('.caution').click();
    await take('removeFile',{id:0});
    show();
    const oldChip = files.querySelector('button');
    show({route:32,action:8,attachments:{items:[{id:9,name:'另一个文件',size:12}]}});
    check(!oldChip.isConnected, '新会话复用了按下的附件按钮');
    show();
    files.querySelector('button').click();
    await take('removeFile',{id:9});
    send.click();
    const sent = await take('send',{text:'',attachments:[9,3],route:31,action:7});
    check(sent.token !== first.token && !JSON.stringify(sent).includes('/demo'), '附件泄露路径或复用标识');
    show({error:'请求失败'});
    check(!send.disabled && !files.hidden, '失败后不能重试');
    edit('重试');
    send.click();
    const retry = await take('send',{text:'重试',attachments:[9,3]});
    show({accepted:sent.token});
    check(send.disabled && input.value === '重试', '旧回执清空了草稿');
    state.attachments = {items:[]};
    show({busy:true, action:8, accepted:retry.token});
    show();
    check(input.value === '' && files.hidden && send.disabled, '丢失短暂接收回执');

    state.references = {generation:5, artifacts:['report.md'], files:[]};
    show();
    $('addFile').click();
    $('addArtifact').click();
    buttons().find(b => b.textContent === 'report.md').click();
    await take('addReference',{generation:5,artifact:true,id:0});
    input.focus();
    key(input,'@');
    await take('listReferences',{refresh:true});
    const search = $('toolPop').querySelector('input');
    search.value = 'lib';
    search.dispatchEvent(new Event('input',{bubbles:true}));
    await take('listReferences',{query:'lib'});
    show({references:{generation:6,artifacts:[],files:[{id:14,name:'lib.rs'}]}});
    check(document.activeElement === search && search.value === 'lib', '搜索结果更新丢失焦点或查询');
    buttons().find(b => b.textContent === 'lib.rs').click();
    await take('hideReferences');
    await take('addReference',{generation:6,id:14,route:31,action:7});
    show({project:null,attachments:{items}});
    key(input,'@');
    check(!$('toolPop').querySelector('input'), '无项目时仍显示搜索框');
    buttons().find(b => b.textContent === '选择项目文件夹…').click();
    buttons().find(b => b.textContent === '取消').click();
    check($('toolPop').hidden, '切换项目取消后未关闭');
    show();
    input.focus();
    key(input,'/');
    check(buttons().some(b => b.textContent.includes('/project')), '命令菜单不可用');
    key(document.activeElement,'Escape');
    check($('toolPop').hidden, 'Esc 未关闭菜单');
    edit('跨服务草稿');
    show({provider:'Pi',route:32,action:9,attachments:undefined});
    $('addFile').click();
    check($('addPhotos').disabled && !$('delegateAgent').disabled && files.hidden, '非 Codex 服务仍可添加附件');
    $('delegateAgent').click();
    $('assign-pi').click();
    await take('startDelegate',{provider:'pi',route:32,action:9});
    check(input.value === '跨服务草稿' && document.activeElement === input, '委派影响主输入框');
    show({ready:false,error:'离线'});
    send.click();
    await take('retry',{route:31,action:7});
    show();
    $('collaborate').click();
    send.click();
    const collab = await take('send',{collaborate:true,text:'跨服务草稿'});
    edit('跨服务草稿');
    show({accepted:collab.token});
    check(input.value === '跨服务草稿', '重新编辑相同文本后被误清空');
    edit('');
    await checkDecisions(receive, expectReact, take);
    post({kind:'composerBarrier'});
    await take('composerBarrier');
  } finally {
    post({kind:'composerEnd'});
    window.xqPacket = original;
  }
}
