// 此画笔同时用于桌面小图块和图鉴。布局来自第二版手稿，双耳固定在头部变换中。
import { local, shoe } from './transform.js';

const palette = { ink: '#080909', paper: '#fff', print: '#6194a9', letter: '#226477' };
const inkPaths = new Map();
const TAU = 2 * Math.PI;
const wave = (n) => Math.sin(Math.PI * n);
function shape(g, d, fill, outline, width = 1) {
  let p;
  if (typeof d === 'string') {
    if (!inkPaths.has(d)) inkPaths.set(d, new Path2D(d));
    p = inkPaths.get(d);
  } else p = d;
  if (fill) {
    g.fillStyle = fill;
    g.fill(p);
  }
  if (outline) {
    g.strokeStyle = outline;
    g.lineWidth = width;
    g.stroke(p);
  }
}
function dot(g, x, y, rx, ry, color, angle = 0) {
  g.beginPath();
  g.ellipse(x, y, rx, ry, angle, 0, TAU);
  g.fillStyle = color;
  g.fill();
}
function line(g, curve, color, width) {
  g.strokeStyle = color;
  g.lineWidth = width;
  g.stroke(curve);
}
function antenna(g, p, rim) {
  const a = new Path2D();
  a.moveTo(0, -44);
  a.quadraticCurveTo(-1, -57, p.tipX, p.tipY);
  if (rim) {
    line(g, a, palette.paper, 13);
    dot(g, p.tipX, p.tipY, 9.9, 7.2, palette.paper);
    return;
  }
  line(g, a, palette.ink, 8.8);
  dot(g, p.tipX, p.tipY, 7.8, 5.2, palette.ink, -0.04);
}
// 耳廓和头共用同一个局部坐标系，只允许天线末端有迟滞。
function face(g, p, rim) {
  const { paper, ink } = palette;
  g.save();
  g.translate(p.x, p.y - 96);
  g.rotate(p.tilt);
  g.scale(1 + p.squish * 0.48, 1 - p.squish);
  antenna(g, p, rim);
  g.translate(-96, -86);
  const ears = [
    'M44 68 C26 68 11 106 40 104 C56 103 61 67 44 68Z',
    'M155 67 C185 64 184 99 157 101 C140 102 140 69 155 67Z',
  ];
  const head = 'M92 37 C134 33 157 53 157 84 C157 114 127 136 96 136 C65 136 39 122 40 90 C41 61 60 40 92 37Z';
  const turn = p.yaw || 0, front = Math.cos(turn), side = Math.sin(turn);
  g.save();
  if (turn) {
    g.translate(96, 0);
    g.scale(0.35 + 0.65 * Math.abs(front), 1);
    g.translate(-96, 0);
  }
  if (rim) {
    for (const path of ears) shape(g, path, paper, paper, 4);
    g.restore();
    shape(g, head, paper, paper, 4);
    g.restore();
    return;
  }
  for (const path of ears) shape(g, path, ink);
  shape(g, 'M43 77 C35 78 28 96 39 95 C45 95 49 76 43 77Z M157 76 C172 75 166 91 157 91 C151 91 151 77 157 76Z', paper);
  g.restore();
  shape(g, head, ink);
  const inside = 'M50 90 C51 62 70 44 96 46 C127 48 145 61 145 84 C145 108 117 126 94 126 C66 126 49 113 50 90Z';
  shape(g, inside, paper);
  if (turn) {
    // 近侧耳朵绕过轮廓，五官投影到脸的正面，转到背面时完全遮住。
    const earX = 96 - Math.sign(side) * (12 + 55 * Math.abs(front));
    const width = 12 * side ** 2;
    dot(g, earX, 86, width, 16, ink);
    dot(g, earX, 86, width * 0.44, 8, paper);
    if (front <= 0.02) { g.restore(); return; }
    g.clip(inkPaths.get(inside));
    g.translate(96 + 47 * side, 0);
    g.scale(front, 1);
    g.translate(-96, 0);
  }
  g.translate(p.look, p.down || 0);
  if (p.puff != null) {
    shape(g, 'M70 68 L84 75 L70 81 M122 68 L108 75 L122 81', null, ink, 5);
    dot(g, 102, 100, 10, 8, ink);
  } else if (p.proud) {
    shape(g, 'M70 74 Q77 67 85 73 M107 72 Q114 65 121 71', null, ink, 5.7);
    shape(g, 'M85 95 Q107 111 124 84', null, ink, 7.8);
  } else if (p.startle) {
    dot(g, 79, 72, 6.2, 8, ink);
    dot(g, 114, 72, 6.2, 8, ink);
    dot(g, 102, 96, 7.5, 9.5, ink);
    dot(g, 102, 96, 2.6, 4.5, paper);
  } else if (p.hum) {
    shape(g, 'M68 75 Q76 83 84 75 M106 73 Q113 81 121 73', null, ink, 6.5);
    shape(g, 'M93 88 Q112 88 102 95 Q115 105 96 104', null, ink, 6.2);
  } else {
    if (p.blink) shape(g, 'M74 75 Q80 78 86 75 M110 74 Q115 77 120 74', null, ink, 3.6);
    else {
      dot(g, 80, 74.5, 6.2, 7.1, ink, -0.17);
      dot(g, 115, 73.8, 5.5, 5.9, ink, 0.15);
    }
    // 低头时嘴角少移一点，给下颌留出白边。
    if (p.down != null) g.translate(-p.look * 0.45, -Math.max(0, p.down) * 0.67);
    shape(g, 'M95.5 104 C109 112 121 104 126.5 90', null, ink, 8.3);
  }
  g.restore();
}

// 同一条曲线从腿根贯穿脚踝，直至鞋内。底色描边仅在全角色最底一层画一次。
function limb(g, p, f, rim) {
  const root = local(p, 10.5 * f.side, 35);
  const ankle = shoe(f, 0, 3),
    inside = shoe(f, 0, 10);
  const guide = shoe(f, 0, -Math.min(10, (ankle.y - root.y) * 0.32));
  const calf = new Path2D();
  calf.moveTo(root.x, root.y);
  calf.bezierCurveTo(
    root.x + (ankle.x - root.x) * 0.38 + f.knee,
    root.y + (ankle.y - root.y) * 0.38,
    guide.x,
    guide.y,
    ankle.x,
    ankle.y,
  );
  calf.lineTo(inside.x, inside.y);
  const toe = 10 + 26 * f.width;
  const boot = new Path2D();
  boot.moveTo(-9.5, 3);
  boot.quadraticCurveTo(-9.5, -5, 0, -5);
  boot.quadraticCurveTo(8, -5, 9.5, -4);
  boot.bezierCurveTo(10 + 13 * f.width, -10, toe, -6, toe, 6);
  boot.bezierCurveTo(toe, 18, 10 + 15 * f.width, 22, 9, 22);
  boot.lineTo(0, 22);
  boot.quadraticCurveTo(-9.5, 22, -9.5, 14);
  boot.closePath();
  function fillBoot(d, fill, stroke, width) {
    g.save();
    g.translate(f.x, f.y);
    g.rotate(f.angle);
    g.translate(f.toeShift || 0, 0);
    g.scale(f.side, 1);
    shape(g, d, fill, stroke, width);
    g.restore();
  }
  const { ink, paper } = palette;
  line(g, calf, rim ? paper : ink, rim ? 23 : 19);
  fillBoot(boot, rim ? paper : ink, rim ? paper : null, 4);
  if (!rim) {
    line(g, calf, paper, 5.1);
    const inset = new Path2D(),
      end = toe - 9;
    inset.moveTo(-2.55, 4);
    inset.lineTo(2.55, 4);
    inset.quadraticCurveTo(2.55, 7, 5, 5.4);
    inset.bezierCurveTo(11, 2, end, 0, end, 7);
    inset.bezierCurveTo(end, 13, 15, 13.5, 5, 13.5);
    inset.lineTo(1, 13.5);
    inset.quadraticCurveTo(-2.55, 13.5, -2.55, 10);
    inset.closePath();
    fillBoot(inset, paper);
  }
}
export function drawInk(g, p) {
  g.lineJoin = g.lineCap = 'round';
  // 远腿、近腿始终按同一顺序叠放，交叉时不按坐标交换左右腿。
  for (const rim of [true, false]) {
    for (const f of p.feet) limb(g, p, f, rim);
    face(g, p, rim);
  }
  const t = p.clock;
  if (p.puff != null) {
    const u = p.puff;
    g.save();
    g.translate(43 + 46 * u, -61 + 30 * u);
    g.rotate(0.43);
    g.globalAlpha = wave(u);
    const gust = 'M4 -6 L20 -15 M10 0 L30 0 M4 6 L20 15';
    shape(g, gust, null, palette.paper, 8);
    shape(g, gust, null, palette.print, 4);
    g.restore();
  }
  if (p.yaw != null) {
    g.save();
    g.globalAlpha = Math.abs(Math.sin(p.yaw));
    const trail = 'M-64 -44 C-105 -30 -48 -15 37 -27 M50 -52 Q110 -49 63 -33';
    shape(g, trail, null, palette.paper, 6);
    shape(g, trail, null, palette.print, 3);
    g.restore();
  }
  if (p.flake) {
    const { x, y, angle, size } = p.flake;
    g.save();
    g.translate(x, y);
    g.rotate(angle);
    g.scale(size, size);
    const branch = 'M0 0 V-14 M-5 -10 L0 -6 L5 -10';
    for (const rim of [true, false]) {
      for (let i = 0; i < 6; i++) {
        shape(g, branch, null, rim ? palette.paper : '#388ac7', rim ? 6 : 3);
        g.rotate(TAU / 6);
      }
    }
    g.restore();
  }
  if (p.bang > 0) {
    g.save();
    g.translate(-91, -157 - 11 * p.bang);
    g.rotate(-0.29);
    g.scale(p.bang, p.bang);
    shape(g, 'M0 -14V4', null, '#fff3b0', 7);
    dot(g, 0, 15, 3.8, 3.8, '#fff3b0');
    g.restore();
  }
  if (p.stars) {
    for (const [x, y, start, length, size] of [
      [-91, -151, 0.39, 1.07, 1.24], [-112, -123, 0.59, 0.87, 0.65],
      [69, -176, 0.72, 0.84, 0.77], [-89, -154, 1.48, 0.57, 0.48],
    ]) {
      const k = (p.stars - start) / length;
      if (k <= 0 || k >= 1) continue;
      const scale = size * wave(k) ** 0.7;
      g.save();
      g.translate(x, y - 8 * k);
      g.rotate(0.12);
      g.scale(scale, scale);
      dot(g, 0, 0, 15, 15, '#ffed8522');
      const star = 'M0 -17 Q1 -2 14 0 Q1 2 0 17 Q-1 2 -14 0 Q-1 -2 0 -17Z';
      shape(g, star, '#ffbf43');
      g.scale(0.53, 0.53);
      shape(g, star, '#fff8d5');
      g.restore();
    }
  }
  if (p.hum) {
    const k = t % 1;
    g.save();
    g.translate(86 + 23 * k, -124 - 35 * k);
    g.rotate(0.19 + 0.18 * k);
    g.globalAlpha = wave(k) ** 0.55;
    const note = 'M-2 0 L-2 -19 Q7 -18 11 -12 L11 -7 Q5 -12 2 -12 L2 0Z';
    shape(g, note, palette.letter, palette.paper, 2.3);
    dot(g, -5, 0, 7, 4.5, palette.letter, -0.36);
    g.restore();
  }
  if (p.dust >= 0 && p.dust < 1) {
    const u = p.dust;
    g.save();
    g.globalAlpha = Math.min(1, u / 0.08);
    for (let j = 0; j < 8; j++) {
      const x = p.x + (j % 2 ? 1 : -1) * (48 + u * (19 + 8 * (j % 4)));
      dot(g, x, -4 - wave(u) * (9 + j * 2.6), 3.9 * (1 - u), 3.3 * (1 - u), j % 3 ? palette.paper : palette.print);
    }
    g.restore();
  }
}

// 图集右下角独立保留 256 方格。只更新这一格实际用到的缩小层，不重建全屏图集。
export const INK_TILE = { x: 1792, y: 768, size: 256, baseline: 218 };
// 复用刚画出的 64 像素缩小层，原作帧和手绘动作都按可见轮廓取界，无需读回 WebGL。
function inkBounds(g) {
  const n = g.canvas.width, a = g.getImageData(0, 0, n, n).data;
  let left = n, top = n, right = 0, bottom = 0;
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    if (a[(y * n + x) * 4 + 3] < 24) continue;
    left = Math.min(left, x); right = Math.max(right, x + 1);
    top = Math.min(top, y); bottom = Math.max(bottom, y + 1);
  }
  if (!right) return null;
  const k = INK_TILE.size / n;
  return { left: (left - n / 2) * k, right: (right - n / 2) * k,
    top: top * k - INK_TILE.baseline, bottom: bottom * k - INK_TILE.baseline };
}

// The four idle frames share their leg anchors. Keep the original expression
// and planted shoes, drawing the knees between those anchors at the new height.
function idleCushion(g, pose) {
  const frame = originalCanvas(pose.original);
  const y = -pose.original.baseline;
  const dy = pose.y;
  g.save();
  g.translate(0, y);
  g.lineCap = 'round';
  for (const rim of [true, false]) {
    for (const side of [-1, 1]) {
      const leg = new Path2D();
      const x = side * 10.5;
      leg.moveTo(x, 131 + dy);
      leg.quadraticCurveTo(x + side * Math.max(0, dy) * .85, 144 + dy * .5, x, 154);
      line(g, leg, rim ? palette.paper : palette.ink, rim ? 23 : 19);
      if (!rim) line(g, leg, palette.paper, 5);
    }
  }
  g.drawImage(frame, 0, 148, 204, 56, -102, 148, 204, 56);
  g.drawImage(frame, 0, 0, 204, 138, -102, dy, 204, 138);
  g.restore();
}
export function inkTilePainter() {
  const { x, y, size, baseline } = INK_TILE;
  const levels = [0, 1, 2, 3].map((i) => {
    const c = document.createElement('canvas');
    c.width = c.height = size >> i;
    return c.getContext('2d', { willReadFrequently: true });
  });
  let last, bounds;
  return (gl, pose) => {
    // 待机只在眨眼或脚下雪面变化时重绘，细小坡差按四分之一设计像素合并。
    const bodyY = Math.round(pose.y * 4);
    const key = pose.original ? [pose.original.name, pose.original.index, bodyY].join() :
      (pose.clock == null ? [pose.blink, bodyY, ...pose.feet.map((f) => Math.round(f.y * 4))].join() : null);
    if (key != null && key === last) return bounds;
    last = key;
    for (const [i, g] of levels.entries()) {
      const n = size >> i;
      g.clearRect(0, 0, n, n);
      if (i === 0) {
        g.save();
        g.translate(size / 2, baseline);
        if (pose.original?.name === 'idle' && bodyY) idleCushion(g, pose);
        else if (pose.original) g.drawImage(originalCanvas(pose.original), -102, -pose.original.baseline);
        else drawInk(g, pose);
        g.restore();
      } else g.drawImage(levels[i - 1].canvas, 0, 0, n, n);
      gl.texSubImage2D(gl.TEXTURE_2D, i, x >> i, y >> i, gl.RGBA, gl.UNSIGNED_BYTE, g.canvas);
    }
    bounds = inkBounds(levels[2]);
    return bounds;
  };
}

// 纹理格仅保存原作像素。动作、帧号和帧时长由动画控制器决定。
const textures = new Map();
const cutouts = new Map();
export async function loadTextures(data) {
  await Promise.all(Object.entries(data).map(async ([name, url]) => {
    const image = new Image();
    image.src = url;
    await image.decode();
    textures.set(name, image);
  }));
}
export function originalCanvas({ name, index }) {
  const key = name + index;
  if (cutouts.has(key)) return cutouts.get(key);
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 204;
  const ctx = canvas.getContext('2d');
  const draw = (x, y) => ctx.drawImage(textures.get(name), (index % 6) * 200, Math.floor(index / 6) * 200, 200, 200, x, y, 200, 200);
  if (name === 'appear' && index >= 4 && index <= 7) {
    ctx.beginPath();
    ctx.arc(102, 102, 97, 0, Math.PI * 2);
    ctx.clip();
  }
  for (const [x, y] of [[2, 0], [0, 2], [4, 2], [2, 4]]) draw(x, y);
  ctx.globalCompositeOperation = 'source-in';
  ctx.fillStyle = '#fff';
  ctx.fillRect(0, 0, 204, 204);
  ctx.globalCompositeOperation = 'source-over';
  draw(2, 2);
  cutouts.set(key, canvas);
  return canvas;
}
