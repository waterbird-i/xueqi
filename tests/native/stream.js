// 大窗口的两种渲染器共用同一组快照，断言真实 WebView 中的节点和滚动位置。
async function checkStream(receive, expectReact) {
  const stream = document.getElementById('stream');
  const latest = document.getElementById('latest');
  const input = document.querySelector('#composer textarea');
  const show = (messages, extra = {}) => receive(JSON.stringify({
    ready:true, busy:false, status:'就绪', provider:'Codex', messages, ...extra,
  }));
  const bottom = () => stream.scrollHeight - stream.scrollTop - stream.clientHeight < 2;
  const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
  async function until(ready, what) {
    const deadline = performance.now() + 2000;
    while (!ready()) {
      if (performance.now() > deadline) throw Error('消息流未更新：' + what);
      await frame();
    }
  }
  input.focus();
  input.value = '尚未发送';
  input.dispatchEvent(new Event('input'));
  show([], {ready:false, legacyProject:'/example/<test>', action:5, route:3});
  await until(() => stream.querySelectorAll('#empty button').length === 2, '旧项目确认');
  if (stream.querySelector('#empty p').textContent !== '/example/<test>') throw Error('项目路径被解析');
  const oldProject = stream.querySelector('#empty button');
  show([], {ready:false, legacyProject:'/example/other', action:6, route:4});
  await until(() => stream.querySelector('#empty p')?.textContent === '/example/other', '更换待确认项目');
  if (oldProject.isConnected) throw Error('不同项目沿用了旧确认按钮');
  show([], {ready:false, canNew:true});
  await until(() => stream.querySelector('h2')?.textContent === '上次对话尚未恢复', '恢复失败');
  show([]);
  await until(() => stream.querySelector('h2')?.textContent === '想一起做点什么？', '欢迎页');
  if ((stream.firstElementChild.dataset.renderer === 'react') !== expectReact) throw Error('欢迎页渲染路径不符');
  if (input.value !== '尚未发送' || document.activeElement !== input) throw Error('欢迎页更新影响输入');

  const user = {role:'user', text:'<img src=x> **原文**'};
  const reply = {role:'bot', text:'# 小结\n\n**重点** 和 `代码`\n\n```js\n<b>文本</b>\n```'};
  const hint = {role:'hint', text:'选择 → **原文**'};
  const opinion = {role:'opinion', peer:'Pi', text:'<a href="https://example.org">意见</a>'};
  const rows = [user, reply, hint, opinion];
  const tail = {role:'bot', text:'逐行更新\n'.repeat(100)};
  show([...rows, tail], {busy:true});
  await until(() => stream.children.length === 5 && stream.scrollTop > 0 && bottom(), '首次跟随');
  const first = stream.firstElementChild;
  const stable = stream.querySelector('.bot pre');
  if ((first.dataset.renderer === 'react') !== expectReact) throw Error('消息渲染路径不符');
  if (first.textContent !== user.text || stream.querySelector('img,a,script') ||
      stream.querySelector('.hint').textContent !== hint.text ||
      stream.querySelector('.bot > strong')?.textContent !== '小结' ||
      stream.querySelector('.bot p strong')?.textContent !== '重点' ||
      stream.querySelector('code')?.textContent !== '代码' || stable?.textContent !== '<b>文本</b>') {
    throw Error('消息格式或纯文本边界不符');
  }
  const details = stream.querySelector('details');
  if (details.querySelector('p').textContent !== opinion.text) throw Error('独立意见被解析');
  details.querySelector('summary').click();
  await until(() => details.open && !latest.hidden && !bottom(), '展开意见暂停跟随');
  stream.scrollTop = 24;
  await frame();
  const top = stream.scrollTop;
  show([...rows, {...tail, text:tail.text + '新增片段'}], {busy:true});
  await until(() => stream.lastElementChild.textContent.endsWith('新增片段'), '增量回复');
  if (stream.firstElementChild !== first || stream.querySelector('pre') !== stable ||
      stream.querySelector('details') !== details || !details.open ||
      Math.abs(stream.scrollTop - top) > 1 || latest.hidden) throw Error('增量更新改变了阅读位置或展开状态');
  latest.click();
  await until(() => bottom() && latest.hidden, '返回最新消息');
  show([...rows, {...tail, text:tail.text.repeat(2) + '最终内容'}]);
  await until(() => stream.lastElementChild.textContent.endsWith('最终内容') && bottom(), '完整替换后跟随');
  if (stream.textContent.includes('新增片段')) throw Error('已替换的内容仍然可见');
  show([reply, opinion].map(m => ({...m, source:'Codex'})), {provider:'Pi', route:4});
  await until(() => stream.children.length === 2 && stream.querySelector('.bot b')?.textContent === 'dodo · Codex', '跨服务与撤回');
  if (stream.textContent.includes('最终内容') || stream.textContent.includes(user.text)) throw Error('撤回内容残留');
  if (expectReact && (stream.querySelector('details') !== details || !details.open)) throw Error('前序消息撤回导致意见折叠');
  show([]);
  show([opinion]);
  await until(() => stream.children.length === 1 && stream.querySelector('details')?.open === false, '新对话重置');
  if (input.value !== '尚未发送') throw Error('消息更新清空草稿');
  input.value = '';
  input.dispatchEvent(new Event('input'));
}
