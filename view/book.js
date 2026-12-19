import { drawPart, birdPortrait } from './winterArt.js';
import { drawInk } from './dodoArt.js';
import { drawPlowBody, drawWheel, PS } from './atlas.js';
import { post } from './bridge.js';

// WebKit 会把小于一个 CSS 像素的阴影位移取整为零。只给深底原作缩略图合成
// 与原版相同的上下白色剪影，保留预览 GIF、原始素材及桌面画笔。
const rims = new Map();
async function rimmedThumbnail(src) {
  const image = new Image();
  image.src = src;
  await image.decode();
  const canvas = document.createElement('canvas');
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  const c = canvas.getContext('2d');
  const offset = Math.round(canvas.width * 0.6 / 36);
  for (const dy of [-offset, 0, offset]) c.drawImage(image, 0, dy);
  c.globalCompositeOperation = 'source-in';
  c.fillStyle = '#fff';
  c.fillRect(0, 0, canvas.width, canvas.height);
  c.globalCompositeOperation = 'source-over';
  c.drawImage(image, 0, 0);
  return canvas.toDataURL('image/png');
}
function thumbnail(element, file) {
  const src = window.xqOriginals[file].png;
  element.src = src;
  if (!document.body.classList.contains('mac')) return;
  if (!rims.has(file)) rims.set(file, rimmedThumbnail(src));
  rims.get(file).then(url => {
    if (element.src !== src) return;
    element.dataset.rim = 'true';
    element.src = url;
  });
}

function paint(canvas, stage) {
  const c = canvas.getContext('2d');
  const { actors, foot, origin, inkScale, dir, encounter, car, wheel } = stage;
  const scale = canvas.width / stage.size;
  c.resetTransform();
  c.clearRect(0, 0, canvas.width, canvas.height);
  c.setTransform(scale, 0, 0, scale, canvas.width / 2 - origin.x * scale,
    canvas.height * stage.baseline - origin.y * scale);
  if (car) {
    c.save();
    c.translate(car[0].x, car[0].y);
    c.scale(1 / PS, 1 / PS);
    drawPlowBody(c);
    c.restore();
    for (const at of car.slice(1)) {
      c.save();
      c.translate(at.x, at.y);
      c.rotate(wheel);
      c.translate(-7, -7);
      drawWheel(c, 14);
      c.restore();
    }
  }
  function ink() {
    if (!actors.pose) return;
    c.save();
    c.translate(foot.x, foot.y);
    c.scale(inkScale * dir, inkScale);
    drawInk(c, actors.pose);
    c.restore();
  }
  for (const s of actors.sprites) {
    if (s.name === 'inkHead') { ink(); continue; }
    c.save();
    c.translate(s.x, s.y);
    c.rotate(s.angle);
    c.scale(s.w / 64, s.h / 64);
    c.globalAlpha = s.alpha;
    if (s.name === 'shadow' || s.name === 'flake') {
      c.fillStyle = s.name === 'shadow' ? '#34547766' : '#9fcfff';
      c.beginPath();
      c.arc(0, 0, 24, 0, Math.PI * 2);
      c.fill();
    } else drawPart(c, s.name);
    c.restore();
  }
  if (encounter) ink();
}

export function compendium() {
  const byId = id => document.getElementById(id);
  const grid = byId('actions'), canvas = byId('preview'), original = byId('original');
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  let catalog, character, selected, open = false, shown = false, revision = 0, replayUrl;
  // 新对象 URL 让一次性 GIF 每次都从首帧开始，切页或收起即时撤销上一份。
  const originalFiles = new Map();
  function replay(file) {
    if (!originalFiles.has(file)) {
      const data = atob(window.xqOriginals[file].gif.split(',')[1]);
      const bytes = Uint8Array.from(data, c => c.charCodeAt(0));
      originalFiles.set(file, new Blob([bytes], { type: 'image/gif' }));
    }
    replayUrl = URL.createObjectURL(originalFiles.get(file));
    return replayUrl;
  }
  birdPortrait(byId('bird-icon').getContext('2d'), byId('bird-icon').width);
  function play(explicit = false) {
    revision++;
    original.removeAttribute('src');
    if (replayUrl) {
      URL.revokeObjectURL(replayUrl);
      replayUrl = undefined;
    }
    const visible = !!(selected && shown && open && !document.hidden);
    const animate = explicit || !reduced.matches;
    post({ kind: 'preview', revision, id: selected?.id, character, visible, animate });
    if (!visible) return;
    original.hidden = !selected.file;
    canvas.hidden = !!selected.file;
    if (selected.file) {
      const art = window.xqOriginals[selected.file];
      original.src = animate ? replay(selected.file) : art.png;
    }
  }
  function select(entry, explicit) {
    selected = entry;
    for (const b of grid.children) {
      const on = b.dataset.action === entry.id;
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
    }
    byId('origin').textContent = entry.origin;
    byId('action-name').textContent = entry.title;
    byId('description').textContent = entry.text;
    play(explicit);
  }
  function render(next, enabled) {
    byId('book-throw').disabled = !enabled;
    if (!catalog || character === next) return;
    character = next;
    const bird = character === 'bird';
    const portrait = byId('dodo');
    const g = portrait.getContext('2d');
    g.resetTransform();
    g.clearRect(0, 0, portrait.width, portrait.height);
    if (bird) birdPortrait(g, portrait.width);
    else paint(portrait, catalog.portrait);
    byId('throw').querySelector('span').textContent = bird ? '让渡渡鸟扔雪球' : '让 dodo 扔雪球';
    const entries = catalog[character];
    grid.classList.toggle('ink-actions', !bird);
    byId('total').textContent = '共 ' + entries.length + ' 个动作';
    grid.replaceChildren();
    for (const entry of entries) {
      const button = document.createElement('button');
      button.dataset.action = entry.id;
      if (['walk', 'play', 'encounter'].includes(entry.group)) button.dataset.group = entry.group;
      if (entry.group === 'walk' || entry.group === 'play') {
        button.setAttribute('aria-label', entry.origin.replace(' · ', ' ') + ' ' + entry.title);
      }
      const icon = document.createElement(entry.file ? 'img' : 'canvas');
      icon.setAttribute('aria-hidden', 'true');
      if (entry.file) thumbnail(icon, entry.file);
      else {
        icon.width = icon.height = 150;
        paint(icon, entry.thumb);
      }
      button.append(icon, entry.title);
      button.addEventListener('click', () => select(entry, true));
      grid.append(button);
    }
    select(entries.find(e => e.id === selected?.id) || entries[0], false);
  }
  byId('replay').addEventListener('click', () => play(true));
  document.addEventListener('visibilitychange', () => play());
  reduced.addEventListener('change', () => play());
  return {
    init(data, action) {
      catalog = data;
      if (action) selected = { id: action };
      thumbnail(document.querySelector('.characters [data-v=dodo] img'), 'idle');
    },
    render,
    show(visible) { open = visible; play(); },
    visible(visible) { shown = visible; play(); },
    draw(data) {
      if (shown && open && revision === data.revision && selected?.id === data.stage.id &&
        data.stage.character === character) paint(canvas, data.stage);
    },
  };
}
