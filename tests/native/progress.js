// 两端用同一组离线快照走真实消息桥。React 提交 DOM 的时间可能晚于消息回调。
async function checkProgress(receive, expectReact) {
  const region = document.getElementById('progress');
  const show = (plan, extra = {}) => receive(JSON.stringify({
    ready: true, busy: true, status: '执行中', messages: [], plan, ...extra,
  }));
  async function until(ready, what) {
    const deadline = performance.now() + 2000;
    while (!ready()) {
      if (performance.now() > deadline) throw Error('进度区未更新：' + what);
      await new Promise(resolve => requestAnimationFrame(resolve));
    }
  }
  const plan = [{step:'读取', status:'completed'}, {step:'核对', status:'inProgress'}];
  show(plan);
  await until(() => !region.hidden && region.querySelector('button')?.textContent === '1/2　核对', '首屏');
  const toggle = region.querySelector('button');
  if ((toggle.dataset.renderer === 'react') !== expectReact) throw Error('进度渲染路径不符');
  toggle.focus();
  toggle.click();
  await until(() => toggle.getAttribute('aria-expanded') === 'true' && !region.querySelector('ol').hidden, '展开');
  show(plan, {messages:[{role:'bot', text:'流式更新'}]});
  if (region.querySelector('button') !== toggle) throw Error('流式消息重建了进度按钮');
  const longPlan = [
    ...plan,
    ...Array.from({length:40}, (_, i) => ({step:'待办 ' + (i + 1), status:'pending'})),
    {step:'<img src=x>', status:'unknown'},
  ];
  show(longPlan);
  await until(() => region.querySelectorAll('li').length === longPlan.length, '步骤变化');
  // 旧页面会在步骤发生变化时重建按钮并恢复焦点。
  const updated = region.querySelector('button');
  if (updated !== document.activeElement) throw Error('步骤变化后焦点丢失');
  if (updated.getAttribute('aria-expanded') !== 'true' || region.querySelector('ol').hidden) {
    throw Error('步骤变化后意外折叠');
  }
  if (region.querySelector('img') || region.querySelector('li:last-child').textContent !== '·  <img src=x>') {
    throw Error('未按纯文本展示未知状态步骤');
  }
  region.scrollTop = 36;
  const top = region.scrollTop;
  if (top <= 0) throw Error('长计划未产生滚动区域');
  show(longPlan, {messages:[{role:'bot', text:'继续更新'}]});
  await new Promise(resolve => requestAnimationFrame(resolve));
  if (region.scrollTop !== top || document.activeElement !== updated || region.querySelector('ol').hidden) {
    throw Error('流式消息改变了进度区滚动位置、焦点或展开状态');
  }
  show(plan, {busy:false});
  await until(() => region.hidden && !region.childElementCount, '中断后清空');
  show(null, {activity:'等待回复'});
  await until(() => !region.hidden && region.textContent === '等待回复', '只有活动提示');
  show([{step:'核对', status:'completed'}], {busy:false});
  await until(() => region.querySelector('button')?.textContent === '1/1　计划已完成' &&
    region.querySelector('ol')?.hidden, '已完成的新计划默认折叠');
}
