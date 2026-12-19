import { post } from './bridge.js';
import { renderIconSet } from './folderArt.js';
// 只在专用临时配置的隔离试跑页面装入。没有代码执行、磁盘读写或任意导航接口。
// 只在隔离页面替换减弱动态偏好的来源，保留生产图鉴的监听、重播与分帧调用。
const systemMatch = window.matchMedia.bind(window);
const motion = systemMatch('(prefers-reduced-motion: reduce)');
let overrideMotion, lastOriginal, originalChanges = 0;
const probeMotion = new EventTarget();
Object.defineProperty(probeMotion, 'matches', { get: () => overrideMotion ?? motion.matches });
motion.addEventListener('change', () => probeMotion.dispatchEvent(new Event('change')));
window.matchMedia = query => query === '(prefers-reduced-motion: reduce)' ? probeMotion : systemMatch(query);
window.xqLab = packet => {
  if (packet.kind !== 'verify') return;
  if (packet.delayPanelAck > 0) {
    const ms = Math.min(3000, Math.floor(packet.delayPanelAck));
    window.xqDelayPanel = reply => {
      window.xqDelayPanel = undefined;
      setTimeout(() => post(reply), ms);
    };
  }
  if (Object.hasOwn(packet, 'reduced')) {
    overrideMotion = packet.reduced;
    probeMotion.dispatchEvent(new Event('change'));
  }
  const query = s => document.querySelector(s);
  const target = packet.selector && query(packet.selector);
  if (target && packet.press) target.click();
  if (target && packet.value !== undefined) {
    target.value = packet.value;
    target.dispatchEvent(new Event('input', { bubbles:true }));
  }
  if (packet.icon) {
    post({kind:'iconProof', styleId:packet.icon, images:renderIconSet(packet.icon)});
    return;
  }
  if (packet.escape) window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  if (target && packet.reveal) target.scrollIntoView({block:'nearest',behavior:'instant'});
  const rect = query('#drop').getBoundingClientRect();
  const canvas = query('#preview');
  const original = query('#original');
  const source = original.getAttribute('src');
  if (source !== lastOriginal) originalChanges++;
  lastOriginal = source;
  const visible = query('[data-view].on');
  if (Number.isFinite(packet.scroll)) visible.scrollTop = packet.scroll;
  const info = {
    scroll: visible.scrollTop, update: query('#update').textContent, tip: query('#tip').open,
    kind:'verified', ticket:packet.ticket, matched:!!target, version:query('#ver').textContent,
    active:document.activeElement?.id, tab:visible?.dataset.view,
    character:query('.characters .on')?.dataset.v, title:query('#action-name').textContent,
    count:query('#actions').children.length, selected:query('#actions .on')?.dataset.action,
    status:query('#status').textContent, styles:query('#styles').children.length,
    depth:query('#st-depth').textContent, flakes:query('#st-flakes').textContent,
    next:query('#st-plow').textContent, resume:query('#snooze-title').textContent, visible:!document.hidden,
    controls:[...document.querySelectorAll('[data-set]')].map(node => [node.dataset.set, node.type === 'checkbox' ? node.checked : node.value]),
    stats:[...document.querySelectorAll('.chip .v')].map(node => node.textContent),
    style:query('#styles .on')?.textContent, toast:query('#toast').textContent,
    rims:[...document.querySelectorAll('.characters img, #actions img')].map(el =>
      [el.dataset.rim === 'true', el.complete && el.naturalWidth > 0]),
    snooze:!query('#snooze-sheet').inert, reduced:matchMedia('(prefers-reduced-motion: reduce)').matches,
    drop:[rect.left+rect.width/2, rect.top+rect.height/2], bookThrow:!query('#book-throw').disabled,
    settings:query('[data-seg=quality] .on')?.dataset.v, controlsEnabled:query('#enabled').checked,
    hero:query('#throw span').textContent, original:!original.hidden && original.naturalWidth,
    originalChanges, originalLoaded:original.complete && original.naturalWidth > 0,
    source:source?.startsWith('blob:') ? 'gif' : (source?.startsWith('data:image/png;') ? 'png' : 'none'),
    nativeReduced:motion.matches,
    buttonName:target?.textContent.trim(), css:[innerWidth,innerHeight,devicePixelRatio],
    canvas:packet.takeCanvas && !canvas.hidden ? canvas.toDataURL('image/png') : undefined
  };
  post(info);
};
