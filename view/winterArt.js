import { INK_TILE } from './dodoArt.js';

// 雪球、雪人、渡渡鸟在启动时一次性绘入图集。黑白 dodo 独占下沿一格。
// 每个图块用中心为原点的 64 × 64 设计坐标，面板也复用这一套画笔。
const TAU = Math.PI * 2;
function oval(g, x, y, rx, ry, fill, angle = 0) {
  g.beginPath(); g.ellipse(x, y, rx, ry, angle, 0, TAU); g.fillStyle = fill; g.fill();
}
function path(g, d, fill, stroke, width = 1) {
  const p = new Path2D(d);
  if (fill) { g.fillStyle = fill; g.fill(p); }
  if (stroke) {
    g.lineWidth = width; g.strokeStyle = stroke; g.lineCap = 'round'; g.lineJoin = 'round'; g.stroke(p);
  }
}
function shade(g, y0, y1, ...colors) {
  const grad = g.createLinearGradient(0, y0, 0, y1);
  colors.forEach((c, i) => grad.addColorStop(i / (colors.length - 1), c));
  return grad;
}
function snow(g) {
  const gr = g.createRadialGradient(-10, -14, 2, -4, -7, 38);
  for (const [stop, color] of [[0, '#fff'], [0.46, '#f5fcff'], [0.74, '#c9e5fb'], [0.92, '#86b2dc'], [1, '#d5efff']]) {
    gr.addColorStop(stop, color);
  }
  oval(g, 0, 0, 30.5, 30.5, '#40688a91');
  oval(g, 0, 0, 30, 30, gr);
  path(g, 'M-26 -10 Q-18 -29 3 -28', null, '#ffffffd9', 1.6);
}
function grain(g) {
  for (let i = 1; i < 124; i++) {
    const a = i * 2.4, r = Math.sqrt(i / 124) * 28, size = 0.36 + (i % 5) * 0.16;
    const x = Math.sin(a) * r, y = Math.cos(a) * r;
    oval(g, x, y, size, size * 0.8, i % 3 ? '#ffffffc0' : '#6a9ec857');
  }
  for (const [x, y] of [[-16, 7], [4, -22], [13, 14]]) {
    oval(g, x, y, 2.2, 1.7, '#6495c344', 0.4);
    oval(g, x, y + 1, 1.9, 1.2, '#ffffffaa', 0.4);
  }
}
function ring(g) {
  oval(g, 0, 0, 28, 28, '#92edff32');
  g.setLineDash([4, 4]); g.lineWidth = 2.5; g.strokeStyle = '#b6f6ff'; g.stroke();
}
function branches(g) {
  for (const side of [-1, 1]) {
    g.save(); g.scale(side, 1);
    const up = side === 1 ? -5 : 0;
    g.translate(0, up);
    path(g, 'M10 4 Q19 0 27 -8 M23 -4 L23 -11 M26 -7 L30 -6', null, '#522f30', 2.6);
    path(g, 'M10 3 Q19 -1 27 -9 M23 -5 L23 -11', null, '#bb8060', 0.95);
    g.restore();
  }
}
function buttons(g) {
  for (const y of [-5, 8, 20]) {
    oval(g, 2, y, 3.5, 3.7, '#1f3859'); oval(g, 1, y - 1, 1, 1, '#9ebeda');
  }
}
function smile(g) {
  for (const side of [-1, 1]) {
    const x = 2 + side * 11;
    oval(g, x, -5, 3.25, 4, '#182c47'); oval(g, x - 1, -6.5, 1.2, 1.2, 'white');
    oval(g, x + side * 4, 4, 5.5, 3, '#ff9c9599');
  }
  for (let i = -2; i <= 2; i++) oval(g, 2 + i * 4.6, 13 - i * i, 1.45, 1.45, '#274464');
  path(g, 'M2 -2 Q-3 2 2 6 Q11 6 28 1 Q28 0 2 -2', shade(g, -2, 6, '#ffcc51', '#ff8c1e', '#ce4b1e'), '#d06021', 0.7);
}
function hat(g) {
  path(g, 'M-22 15 Q-27 -17 -6 -20 Q16 -22 21 11 Z', shade(g, -20, 11, '#5c83bf', '#274b8b', '#1d315f'));
  path(g, 'M-21 -2 L-15 2 L-10 -5 L-4 0 L2 -7 L8 -2 L13 -7 L18 -4', null, '#d9f5ff', 2.5);
  path(g, 'M-25 9 Q-2 3 23 6 Q29 7 26 17 Q-1 14 -24 20 Q-29 15 -25 9', shade(g, 6, 20, '#f7ffff', '#a9d3f4'));
  oval(g, -8, -22, 8, 8, '#c6e6ff'); oval(g, -10, -24, 6, 5, '#fff');
}
function scarf(g) {
  path(g, 'M-18 -10 Q-8 0 -19 23 L-9 27 Q3 7 -6 -8', shade(g, -8, 27, '#a52344', '#f34650'));
  path(g, 'M-16 17 L-8 21 M-15 13 L-6 17', null, '#ffc067', 2);
  path(g, 'M-24 -21 Q-4 -14 21 -21 Q27 -20 25 -10 Q3 -1 -23 -8 Q-30 -10 -24 -21',
    shade(g, -21, -6, '#ff805c', '#f44148', '#ab2344'));
  oval(g, -10, -12, 7, 7, '#ff5656');
}
function body(g) {
  path(g, 'M-12 -4 Q-23 -8 -30 -16 Q-30 0 -19 7 Q-22 8 -26 7 Q-21 15 -11 14', '#6187c5', '#243e70', 1.1);
  oval(g, -1, 0, 23, 21, '#243e70');
  oval(g, -1, -0.7, 22, 20.1, shade(g, -20, 20, '#9dceff', '#618ad0', '#344b92'));
  oval(g, 5, 3, 15.5, 16, shade(g, -13, 19, '#9abfe5', '#f7fdff', '#cde9ff'), -0.28);
}
function muffler(g) {
  path(g, 'M-9 -5 Q-21 4 -28 2 L-29 -7 Q-19 -6 -14 -13', '#008e99');
  path(g, 'M-24 -7 L-23 1 M-20 -8 L-19 0', null, '#fbe292', 1.6);
  path(g, 'M-19 -15 Q-4 -6 17 -12 Q23 -11 20 -5 Q2 5 -20 -6 Q-24 -9 -19 -15',
    shade(g, -15, -3, '#96ffe3', '#2bd4bc', '#06899b'), '#1b6287', 0.9);
  oval(g, -12, -6, 5, 5, '#43e2be');
}
function head(g, blink) {
  // 卷起的顶羽、奶白脸颊和带深色钩尖的弯喙。
  path(g, 'M-16 -13 Q-24 -29 -12 -28 Q-7 -27 -7 -20 Q-3 -30 5 -25 Q6 -22 0 -16',
    shade(g, -27, -15, '#cbeeff', '#6c9cdd'), '#35528c', 1.15);
  oval(g, -3, -1, 21.5, 20.7, '#273f74');
  oval(g, -3, -1, 20.5, 19.8, shade(g, -22, 18, '#addbff', '#85b3ed', '#557ac2'));
  path(g, 'M-18 1 Q-18 -12 -6 -11 Q0 -11 2 -8 Q12 -15 17 -4 Q21 9 10 15 Q-7 23 -16 11 Q-19 7 -18 1',
    shade(g, -11, 18, '#fffef0', '#fffdf5', '#d4ebff'));
  for (const [x, w] of [[-7, 4], [10, 3.2]]) {
    if (blink) path(g, 'M' + (x - 3) + ' 0 q3 3 6 0', null, '#202d56', 1.8);
    else {
      oval(g, x, -1, w, 5.3, '#182842'); oval(g, x - 0.7, -3.2, 1.6, 1.8, '#fff');
      oval(g, x + 1.5, 1.4, 0.85, 0.85, '#8ed9ff');
    }
  }
  oval(g, -12, 5, 4.4, 2.4, '#ff9a98ad', 0.16);
  path(g, 'M1 7 Q8 20 20 10 L23 5 Z', shade(g, 7, 16, '#c64b2a', '#ff973a'), '#873d2d', 1);
  path(g, 'M0 7 Q1 1 7 1 Q13 2 18 1 Q28 1 27 11 Q26 16 23 17 Q22 11 16 10 Q4 12 0 7',
    shade(g, 1, 14, '#ffe589', '#ffb33d', '#f37b2f'), '#914a31', 1.05);
  path(g, 'M18 1 Q28 0 27 11 Q26 16 23 17 Q23 10 16 10 Q21 6 18 1', shade(g, 1, 16, '#596484', '#293550', '#152136'));
  path(g, 'M5 4 Q8 3 13 4', null, '#fff4bc', 1.5);
  oval(g, 14, 5, 1.2, 0.8, '#a65a32');
}
function wing(g) {
  path(g, 'M-25 3 Q-27 -15 -6 -16 Q10 -16 26 4 Q28 11 19 11 Q17 18 10 15 Q5 21 -7 15 Q-24 13 -25 3',
    shade(g, -16, 18, '#9ec8fb', '#668fda', '#334d97'), '#233c74', 1.8);
  path(g, 'M3 0 Q9 6 16 7 M-7 3 Q-2 9 6 11', null, '#c0deffab', 2.4);
}
function foot(g) {
  path(g, 'M-19 -7 Q-22 -18 -11 -18 Q-1 -17 1 -9 Q22 -17 28 1 Q30 12 15 12 Q5 17 -10 14 Q-23 15 -24 2 Z',
    shade(g, -18, 13, '#ffdd73', '#ffb03f', '#ec702a'), '#914a31', 2.5);
  path(g, 'M13 4 L17 11 M-1 6 L2 13', null, '#b55532', 2);
}

function santa(g) {
  // 帽子画布宽 64，ink_hat 把它放大到角色的 112 格。脸部黑边约 10 格，白边 2 格。
  const unit = 64 / 112;
  const ink = '#080909', width = 10 * unit, rim = 2 * unit;
  const crown = 'M-21 11 Q-19 -8 -6 -19 C5 -28 19 -19 23 -4 Q16 -10 12 -9 L22 10Z';
  const brim = 'M-22 7 Q-3 1 21 6 Q27 7 25 14 Q24 19 20 18 Q1 14 -21 19 C-27 19 -29 10 -22 7Z';
  const pom = (radius, color) => oval(g, 20.5, -4, radius, radius, color);
  for (const d of [crown, brim]) path(g, d, null, '#fff', width + 2 * rim);
  pom(4 + width + rim, '#fff');
  path(g, crown, '#cf293e', ink, width);
  path(g, 'M-14 0 Q-6 -15 3 -16', null, '#ff7569', 2.3);
  path(g, brim, '#fffcf6', ink, width);
  pom(4 + width, ink);
  pom(4, '#fffaf1');
}
function footprint(g) {
  path(g, 'M-25 -7 Q-24 -18 -16 -18 L-10 -18 L-10 17 L-17 17 Q-26 16 -25 -7Z M-4 -18 C32 -26 36 18 4 17 L-4 17Z', '#182530', '#f1faff', 3);
}

const art = { snow, grain, ring, branches, buttons, smile, hat, scarf, body, muffler, head, closed: g => head(g, true), wing, foot, santa, footprint };

// 图鉴用同一组画笔和精灵坐标绘制预览，无需在设置面板再开一个 WebGL 上下文。
export function drawPart(g, name) {
  art[name](g);
}

export function winterAtlas(put) {
  put('inkHead', INK_TILE.x, INK_TILE.y, INK_TILE.size, INK_TILE.size, () => {});
  Object.entries(art).forEach(([name, draw], i) => {
    put(name, (i % 9) * 224, 308 + Math.floor(i / 9) * 232, 208, 208, g => {
      g.translate(104, 104); g.scale(3.25, 3.25); draw(g);
    });
  });
}

export function birdPortrait(g, size) {
  g.save();
  g.translate(size * 0.49, size * 0.58);
  g.scale(size / 61, size / 61);
  g.save(); g.translate(-1, 9); body(g); g.restore();
  g.save(); g.translate(1, -5); head(g, false); g.restore();
  g.save(); g.translate(-1, 18); muffler(g); g.restore();
  g.translate(-12, 18); g.rotate(0.38); g.scale(0.39, 0.39); wing(g);
  g.restore();
}
