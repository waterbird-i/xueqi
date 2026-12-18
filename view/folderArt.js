// Festive folder icons, painted procedurally at 1024×1024 (macOS) and downsampled for Windows .ico sizes.

export const STYLES = [
  { id: 'snowcap', name: '雪顶', palette: 'red' },
  { id: 'lights', name: '彩灯', palette: 'green' },
  { id: 'gift', name: '礼盒', palette: 'blue' },
  { id: 'cabin', name: '小木屋', palette: 'brown' },
  { id: 'frost', name: '霜花', palette: 'ice' },
  { id: 'evergreen', name: '常青树', palette: 'pine' },
  { id: 'candy', name: '拐杖糖', palette: 'candy' },
  { id: 'gingerbread', name: '姜饼', palette: 'ginger' },
];

const PALETTES = {
  red: { back: ['#a40f19', '#7d0a12'], front: ['#ff6b5e', '#e3262f', '#b8141f'] },
  green: { back: ['#0e6a3a', '#094d2a'], front: ['#4fd27b', '#1d9d52', '#127a3e'] },
  blue: { back: ['#1b56ad', '#123f83'], front: ['#6cb6ff', '#2f7fe6', '#1e5fc0'] },
  brown: { back: ['#5e361c', '#432612'], front: ['#c88653', '#9a5b31', '#7a4423'] },
  ice: { back: ['#6fa5cf', '#4f87b4'], front: ['#e9f7ff', '#b4defa', '#86c2ec'] },
  pine: { back: ['#0b4a35', '#073625'], front: ['#2f8f68', '#1a6e4f', '#0f563c'] },
  candy: { back: ['#c41f2b', '#9a1520'], front: ['#ffffff', '#f6f1f1', '#e6dcdc'] },
  ginger: { back: ['#7a4321', '#5a2f15'], front: ['#d69257', '#b06d36', '#8c5228'] },
};

function rng(seed) {
  let s = seed >>> 0 || 1;
  return () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
}

// geometry of the folder in a 1024 box
const F = { x: 92, w: 840, backTop: 150, frontTop: 262, bottom: 852, r: 58, tabW: 330 };

function backPath(g) {
  const { x, w, backTop, bottom, r, tabW } = F;
  const tabBottom = backTop + 64;
  g.beginPath();
  g.moveTo(x, bottom - r);
  g.lineTo(x, backTop + 40);
  g.quadraticCurveTo(x, backTop, x + 40, backTop);
  g.lineTo(x + tabW - 50, backTop);
  g.bezierCurveTo(x + tabW - 18, backTop, x + tabW - 8, tabBottom, x + tabW + 34, tabBottom);
  g.lineTo(x + w - r, tabBottom);
  g.quadraticCurveTo(x + w, tabBottom, x + w, tabBottom + r);
  g.lineTo(x + w, bottom - r);
  g.quadraticCurveTo(x + w, bottom, x + w - r, bottom);
  g.lineTo(x + r, bottom);
  g.quadraticCurveTo(x, bottom, x, bottom - r);
  g.closePath();
}

function frontPath(g) {
  const { x, w, frontTop, bottom, r } = F;
  g.beginPath();
  g.moveTo(x + r, frontTop);
  g.lineTo(x + w - r, frontTop);
  g.quadraticCurveTo(x + w, frontTop, x + w, frontTop + r);
  g.lineTo(x + w, bottom - r);
  g.quadraticCurveTo(x + w, bottom, x + w - r, bottom);
  g.lineTo(x + r, bottom);
  g.quadraticCurveTo(x, bottom, x, bottom - r);
  g.lineTo(x, frontTop + r);
  g.quadraticCurveTo(x, frontTop, x + r, frontTop);
  g.closePath();
}

function drawFolder(g, pal) {
  // drop shadow
  g.save();
  g.shadowColor = 'rgba(10,15,30,0.35)';
  g.shadowBlur = 34;
  g.shadowOffsetY = 16;
  backPath(g);
  const bg = g.createLinearGradient(0, F.backTop, 0, F.bottom);
  bg.addColorStop(0, pal.back[0]);
  bg.addColorStop(1, pal.back[1]);
  g.fillStyle = bg;
  g.fill();
  g.restore();
  // inner line on back
  g.save();
  backPath(g);
  g.clip();
  g.fillStyle = 'rgba(255,255,255,0.18)';
  g.fillRect(F.x, F.backTop, F.w, 3);
  g.restore();

  g.save();
  g.shadowColor = 'rgba(0,0,0,0.25)';
  g.shadowBlur = 18;
  g.shadowOffsetY = -2;
  frontPath(g);
  const fg = g.createLinearGradient(0, F.frontTop, 0, F.bottom);
  fg.addColorStop(0, pal.front[0]);
  fg.addColorStop(0.45, pal.front[1]);
  fg.addColorStop(1, pal.front[2]);
  g.fillStyle = fg;
  g.fill();
  g.restore();
}

function frontHighlights(g) {
  g.save();
  frontPath(g);
  g.clip();
  const hl = g.createLinearGradient(0, F.frontTop, 0, F.frontTop + 90);
  hl.addColorStop(0, 'rgba(255,255,255,0.42)');
  hl.addColorStop(0.08, 'rgba(255,255,255,0.12)');
  hl.addColorStop(1, 'rgba(255,255,255,0)');
  g.fillStyle = hl;
  g.fillRect(F.x, F.frontTop, F.w, 90);
  const sh = g.createLinearGradient(0, F.bottom - 80, 0, F.bottom);
  sh.addColorStop(0, 'rgba(0,0,0,0)');
  sh.addColorStop(1, 'rgba(0,0,0,0.12)');
  g.fillStyle = sh;
  g.fillRect(F.x, F.bottom - 80, F.w, 80);
  g.restore();
}

// ------------------------------------------------------------------ decorations
function snowCap(g, x0, x1, y, thick, seed, dripMax = 1) {
  const R = rng(seed);
  const pts = [];
  const n = Math.max(4, Math.round((x1 - x0) / 95));
  for (let i = 0; i <= n; i++) pts.push({ x: x0 + ((x1 - x0) * i) / n, y: y - thick * (0.5 + R() * 0.5) });
  g.save();
  g.shadowColor = 'rgba(20,40,80,0.30)';
  g.shadowBlur = 16;
  g.shadowOffsetY = 8;
  g.beginPath();
  g.moveTo(x0 - 10, y + 6);
  g.quadraticCurveTo(x0 - 16, pts[0].y + 8, pts[0].x + 4, pts[0].y);
  for (let i = 1; i < pts.length; i++) {
    const a = pts[i - 1], b = pts[i];
    g.bezierCurveTo(a.x + (b.x - a.x) * 0.2, a.y - thick * 0.42, a.x + (b.x - a.x) * 0.8, b.y - thick * 0.42, b.x, b.y);
  }
  g.quadraticCurveTo(x1 + 18, pts[pts.length - 1].y + 10, x1 + 10, y + 6);
  // drips along the bottom
  let x = x1 + 10;
  while (x > x0 - 10) {
    const w = 46 + R() * 70;
    const d = (18 + R() * 58) * dripMax;
    const nx = Math.max(x0 - 10, x - w);
    g.bezierCurveTo(x - 4, y + d, nx + 4, y + d, nx, y + 6);
    x = nx;
  }
  g.closePath();
  const gr = g.createLinearGradient(0, y - thick * 1.4, 0, y + 50);
  gr.addColorStop(0, '#ffffff');
  gr.addColorStop(0.6, '#f3f8fe');
  gr.addColorStop(1, '#cfdef0');
  g.fillStyle = gr;
  g.fill();
  g.restore();
  // crust highlight + sparkles
  g.save();
  g.globalAlpha = 0.9;
  for (let k = 0; k < 9; k++) {
    const sx = x0 + R() * (x1 - x0), sy = y - thick * (0.2 + R() * 0.6);
    sparkle(g, sx, sy, 6 + R() * 10);
  }
  g.restore();
}

function sparkle(g, x, y, r) {
  g.save();
  g.translate(x, y);
  g.fillStyle = 'rgba(255,255,255,0.95)';
  g.beginPath();
  g.moveTo(0, -r); g.quadraticCurveTo(0, 0, r, 0); g.quadraticCurveTo(0, 0, 0, r); g.quadraticCurveTo(0, 0, -r, 0); g.quadraticCurveTo(0, 0, 0, -r);
  g.fill();
  g.restore();
}

function snowflake(g, x, y, r, color = 'rgba(255,255,255,0.95)', width = r * 0.12) {
  g.save();
  g.translate(x, y);
  g.strokeStyle = color;
  g.lineWidth = width;
  g.lineCap = 'round';
  for (let k = 0; k < 6; k++) {
    g.save();
    g.rotate((k * Math.PI) / 3);
    g.beginPath();
    g.moveTo(0, 0); g.lineTo(0, -r);
    g.moveTo(0, -r * 0.55); g.lineTo(r * 0.24, -r * 0.78);
    g.moveTo(0, -r * 0.55); g.lineTo(-r * 0.24, -r * 0.78);
    g.moveTo(0, -r * 0.3); g.lineTo(r * 0.16, -r * 0.44);
    g.moveTo(0, -r * 0.3); g.lineTo(-r * 0.16, -r * 0.44);
    g.stroke();
    g.restore();
  }
  g.restore();
}

function fairyLights(g, y0, sag, seed) {
  const R = rng(seed);
  const colors = ['#ff4d5e', '#ffd23f', '#4fc3ff', '#5cff8f', '#ff7af0', '#ffa24d'];
  const swoops = [[F.x - 10, y0, F.x + F.w / 2, y0 + 10], [F.x + F.w / 2, y0 + 10, F.x + F.w + 10, y0]];
  for (const [ax, ay, bx, by] of swoops) {
    const cx = (ax + bx) / 2, cy = Math.max(ay, by) + sag;
    g.strokeStyle = '#173b26';
    g.lineWidth = 7;
    g.beginPath(); g.moveTo(ax, ay); g.quadraticCurveTo(cx, cy, bx, by); g.stroke();
    const N = 6;
    for (let i = 1; i < N; i++) {
      const t = i / N;
      const x = (1 - t) * (1 - t) * ax + 2 * (1 - t) * t * cx + t * t * bx;
      const y = (1 - t) * (1 - t) * ay + 2 * (1 - t) * t * cy + t * t * by;
      const col = colors[(i + Math.floor(R() * 6)) % colors.length];
      // glow
      g.save();
      g.globalCompositeOperation = 'lighter';
      const gl = g.createRadialGradient(x, y + 26, 0, x, y + 26, 70);
      gl.addColorStop(0, col + 'aa');
      gl.addColorStop(1, col + '00');
      g.fillStyle = gl;
      g.fillRect(x - 70, y - 44, 140, 140);
      g.restore();
      // socket
      g.fillStyle = '#1d4a30';
      g.fillRect(x - 9, y - 2, 18, 16);
      // bulb
      g.save();
      g.translate(x, y + 12);
      g.rotate((R() - 0.5) * 0.5);
      const bg = g.createRadialGradient(-5, 8, 2, 0, 16, 26);
      bg.addColorStop(0, '#ffffff');
      bg.addColorStop(0.35, col);
      bg.addColorStop(1, col);
      g.fillStyle = bg;
      g.beginPath();
      g.moveTo(-12, 0);
      g.bezierCurveTo(-18, 18, -12, 40, 0, 44);
      g.bezierCurveTo(12, 40, 18, 18, 12, 0);
      g.closePath();
      g.fill();
      g.restore();
    }
  }
}

function ribbon(g, color1, color2) {
  const cx = 600, cy = 520;
  g.save();
  frontPath(g);
  g.clip();
  const rg = g.createLinearGradient(cx - 50, 0, cx + 50, 0);
  rg.addColorStop(0, color2); rg.addColorStop(0.5, color1); rg.addColorStop(1, color2);
  g.fillStyle = rg;
  g.fillRect(cx - 46, F.frontTop, 92, F.bottom - F.frontTop);
  const hg = g.createLinearGradient(0, cy - 46, 0, cy + 46);
  hg.addColorStop(0, color2); hg.addColorStop(0.5, color1); hg.addColorStop(1, color2);
  g.fillStyle = hg;
  g.fillRect(F.x, cy - 46, F.w, 92);
  g.restore();
  // bow
  g.save();
  g.shadowColor = 'rgba(0,0,0,0.3)';
  g.shadowBlur = 14;
  g.shadowOffsetY = 6;
  const loop = (dir) => {
    g.beginPath();
    g.moveTo(cx, cy);
    g.bezierCurveTo(cx + dir * 60, cy - 170, cx + dir * 210, cy - 120, cx + dir * 150, cy - 10);
    g.bezierCurveTo(cx + dir * 120, cy + 40, cx + dir * 40, cy + 20, cx, cy);
    const lg = g.createLinearGradient(cx, cy - 150, cx + dir * 180, cy);
    lg.addColorStop(0, color1); lg.addColorStop(1, color2);
    g.fillStyle = lg;
    g.fill();
  };
  loop(-1); loop(1);
  // tails
  g.fillStyle = color2;
  g.beginPath(); g.moveTo(cx - 10, cy + 10); g.lineTo(cx - 90, cy + 170); g.lineTo(cx - 50, cy + 160); g.lineTo(cx - 40, cy + 200); g.lineTo(cx + 18, cy + 20); g.fill();
  g.beginPath(); g.moveTo(cx + 10, cy + 10); g.lineTo(cx + 100, cy + 160); g.lineTo(cx + 60, cy + 158); g.lineTo(cx + 56, cy + 196); g.lineTo(cx - 14, cy + 20); g.fill();
  g.beginPath(); g.arc(cx, cy, 34, 0, Math.PI * 2);
  g.fillStyle = color1; g.fill();
  g.restore();
}

function pine(g, x, base, h, color = '#0d3b27', snow = true) {
  g.save();
  g.fillStyle = color;
  const tiers = 3;
  for (let t = 0; t < tiers; t++) {
    const ty = base - h * (t / tiers) * 0.8;
    const tw = h * (0.48 - t * 0.11);
    g.beginPath();
    g.moveTo(x - tw, ty);
    g.lineTo(x, ty - h * 0.42);
    g.lineTo(x + tw, ty);
    g.closePath();
    g.fill();
    if (snow) {
      g.fillStyle = 'rgba(255,255,255,0.92)';
      g.beginPath();
      g.moveTo(x - tw * 0.55, ty - h * 0.2);
      g.lineTo(x, ty - h * 0.42);
      g.lineTo(x + tw * 0.55, ty - h * 0.2);
      g.quadraticCurveTo(x, ty - h * 0.26, x - tw * 0.55, ty - h * 0.2);
      g.fill();
      g.fillStyle = color;
    }
  }
  g.fillStyle = '#3b2414';
  g.fillRect(x - h * 0.05, base - 2, h * 0.1, h * 0.1);
  g.restore();
}

function star(g, x, y, r, color) {
  g.save();
  g.translate(x, y);
  g.beginPath();
  for (let i = 0; i < 10; i++) {
    const a = (i * Math.PI) / 5 - Math.PI / 2;
    const rr = i % 2 ? r * 0.45 : r;
    g[i ? 'lineTo' : 'moveTo'](Math.cos(a) * rr, Math.sin(a) * rr);
  }
  g.closePath();
  g.fillStyle = color;
  g.shadowColor = color;
  g.shadowBlur = 20;
  g.fill();
  g.restore();
}

function embossCenter() { return { x: F.x + F.w / 2, y: (F.frontTop + F.bottom) / 2 + 20 }; }

// ------------------------------------------------------------------ styles
const DECOR = {
  snowcap(g) {
    const c = embossCenter();
    snowflake(g, c.x, c.y, 120, 'rgba(255,255,255,0.28)', 16);
    snowCap(g, F.x, F.x + F.w, F.frontTop + 6, 70, 11, 1.2);
    snowCap(g, F.x + 14, F.x + F.tabW - 60, F.backTop + 10, 26, 5, 0.25);
  },
  lights(g) {
    snowCap(g, F.x, F.x + F.w, F.frontTop + 4, 40, 21, 0.6);
    fairyLights(g, F.frontTop + 70, 70, 3);
    const c = embossCenter();
    star(g, c.x, c.y + 120, 56, 'rgba(255,230,120,0.95)');
  },
  gift(g) {
    ribbon(g, '#ffd65a', '#d89b16');
    snowCap(g, F.x, F.x + F.w, F.frontTop + 4, 36, 31, 0.5);
  },
  cabin(g) {
    snowCap(g, F.x, F.x + F.w, F.frontTop + 6, 58, 41, 1.0);
    // snowy hill + pines
    g.save();
    frontPath(g);
    g.clip();
    g.fillStyle = 'rgba(255,255,255,0.92)';
    g.beginPath();
    g.moveTo(F.x, F.bottom);
    g.bezierCurveTo(F.x + 200, F.bottom - 160, F.x + 520, F.bottom - 60, F.x + F.w, F.bottom - 150);
    g.lineTo(F.x + F.w, F.bottom);
    g.closePath();
    g.fill();
    g.restore();
    pine(g, 330, F.bottom - 90, 230);
    pine(g, 470, F.bottom - 70, 170);
    pine(g, 720, F.bottom - 110, 260);
    const R = rng(9);
    for (let i = 0; i < 14; i++) snowflake(g, F.x + 40 + R() * (F.w - 80), F.frontTop + 150 + R() * 260, 10 + R() * 14, 'rgba(255,255,255,0.85)');
  },
  frost(g) {
    const c = embossCenter();
    snowflake(g, c.x, c.y, 190, 'rgba(255,255,255,0.95)', 22);
    snowflake(g, c.x, c.y, 190, 'rgba(120,180,230,0.35)', 6);
    g.save();
    frontPath(g);
    g.clip();
    const R = rng(4);
    g.strokeStyle = 'rgba(255,255,255,0.7)';
    g.lineWidth = 3;
    for (let k = 0; k < 40; k++) {
      const corner = k % 4;
      const ox = corner % 2 ? F.x + F.w : F.x, oy = corner < 2 ? F.frontTop : F.bottom;
      const a = Math.atan2(c.y - oy, c.x - ox) + (R() - 0.5) * 1.4;
      const len = 40 + R() * 140;
      g.beginPath(); g.moveTo(ox, oy); g.lineTo(ox + Math.cos(a) * len, oy + Math.sin(a) * len); g.stroke();
    }
    g.restore();
    snowCap(g, F.x, F.x + F.w, F.frontTop + 4, 32, 51, 0.4);
  },
  evergreen(g) {
    const c = embossCenter();
    pine(g, c.x, c.y + 220, 400, '#e9fff4', false);
    star(g, c.x, c.y - 170, 44, '#ffd54a');
    const ornaments = [[-80, 60, '#ff4d5e'], [70, 20, '#4fc3ff'], [-40, -40, '#ffd23f'], [100, 130, '#ff7af0'], [-120, 150, '#ffd23f'], [20, 110, '#ff4d5e']];
    for (const [dx, dy, col] of ornaments) {
      g.beginPath(); g.arc(c.x + dx, c.y + dy, 18, 0, Math.PI * 2); g.fillStyle = col; g.fill();
      g.beginPath(); g.arc(c.x + dx - 5, c.y + dy - 6, 5, 0, Math.PI * 2); g.fillStyle = 'rgba(255,255,255,0.8)'; g.fill();
    }
    snowCap(g, F.x, F.x + F.w, F.frontTop + 6, 52, 61, 0.9);
  },
  candy(g) {
    g.save();
    frontPath(g);
    g.clip();
    g.fillStyle = '#e3262f';
    for (let x = -600; x < 1200; x += 150) {
      g.beginPath();
      g.moveTo(x, F.bottom); g.lineTo(x + 70, F.bottom); g.lineTo(x + 70 + 600, F.frontTop - 10); g.lineTo(x + 600, F.frontTop - 10);
      g.closePath();
      g.fill();
    }
    g.fillStyle = 'rgba(255,255,255,0.16)';
    g.fillRect(F.x, F.frontTop, F.w, 120);
    g.restore();
    snowCap(g, F.x, F.x + F.w, F.frontTop + 6, 56, 71, 1);
  },
  gingerbread(g) {
    // icing zigzag
    g.save();
    g.strokeStyle = '#fff8f0';
    g.lineWidth = 18;
    g.lineJoin = 'round';
    g.lineCap = 'round';
    g.beginPath();
    const y = F.frontTop + 70;
    for (let x = F.x + 30, k = 0; x <= F.x + F.w - 30; x += 52, k++) g[k ? 'lineTo' : 'moveTo'](x, y + (k % 2 ? 30 : 0));
    g.stroke();
    g.beginPath();
    const y2 = F.bottom - 60;
    for (let x = F.x + 30, k = 0; x <= F.x + F.w - 30; x += 52, k++) g[k ? 'lineTo' : 'moveTo'](x, y2 - (k % 2 ? 26 : 0));
    g.stroke();
    g.restore();
    // gingerbread man
    const c = embossCenter();
    g.save();
    g.translate(c.x, c.y + 10);
    g.fillStyle = '#7a3f17';
    g.beginPath(); g.arc(0, -120, 62, 0, Math.PI * 2); g.fill();
    g.beginPath();
    g.moveTo(-60, -60); g.lineTo(60, -60); g.lineTo(150, -20); g.quadraticCurveTo(170, 20, 130, 30); g.lineTo(70, 10);
    g.lineTo(100, 150); g.quadraticCurveTo(100, 190, 60, 180); g.lineTo(0, 90); g.lineTo(-60, 180); g.quadraticCurveTo(-100, 190, -100, 150);
    g.lineTo(-70, 10); g.lineTo(-130, 30); g.quadraticCurveTo(-170, 20, -150, -20); g.closePath(); g.fill();
    g.fillStyle = '#ffffff';
    for (const [x, yy] of [[-22, -130], [22, -130]]) { g.beginPath(); g.arc(x, yy, 9, 0, Math.PI * 2); g.fill(); }
    g.strokeStyle = '#ffffff'; g.lineWidth = 8; g.lineCap = 'round';
    g.beginPath(); g.arc(0, -112, 26, 0.2, Math.PI - 0.2); g.stroke();
    g.fillStyle = '#ff4d5e';
    for (const yy of [-30, 20, 70]) { g.beginPath(); g.arc(0, yy, 14, 0, Math.PI * 2); g.fill(); }
    g.restore();
    snowCap(g, F.x, F.x + F.w, F.frontTop + 4, 30, 81, 0.5);
  },
};

export function drawFolderIcon(ctx, size, styleId) {
  const style = STYLES.find((s) => s.id === styleId) || STYLES[0];
  if (size !== 1024) {
    // canvas shadows ignore the transform, so smaller sizes are drawn at full size and scaled down
    const big = document.createElement('canvas');
    big.width = big.height = 1024;
    drawFolderIcon(big.getContext('2d'), 1024, styleId);
    ctx.save();
    ctx.clearRect(0, 0, size, size);
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(big, 0, 0, size, size);
    ctx.restore();
    return;
  }
  ctx.save();
  ctx.clearRect(0, 0, size, size);
  drawFolder(ctx, PALETTES[style.palette]);
  frontHighlights(ctx);
  DECOR[style.id](ctx);
  ctx.restore();
}

/** Render all sizes needed for macOS (1024 PNG) and Windows (.ico entries). */
export function renderIconSet(styleId) {
  const big = document.createElement('canvas');
  big.width = big.height = 1024;
  drawFolderIcon(big.getContext('2d'), 1024, styleId);
  const sizes = {};
  for (const s of [256, 48, 32, 16]) {
    // step-down resampling keeps small sizes crisp
    let src = big;
    let cur = 1024;
    while (cur / 2 >= s) {
      const c = document.createElement('canvas');
      cur = Math.max(s, cur / 2);
      c.width = c.height = cur;
      const g = c.getContext('2d');
      g.imageSmoothingQuality = 'high';
      g.drawImage(src, 0, 0, cur, cur);
      src = c;
    }
    if (cur !== s) {
      const c = document.createElement('canvas');
      c.width = c.height = s;
      const g = c.getContext('2d');
      g.imageSmoothingQuality = 'high';
      g.drawImage(src, 0, 0, s, s);
      src = c;
    }
    sizes[s] = src.toDataURL('image/png');
  }
  return { png1024: big.toDataURL('image/png'), sizes };
}
