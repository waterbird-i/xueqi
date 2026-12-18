// Procedurally painted sprite atlas (Canvas2D → WebGL texture). Everything is vector-drawn at high
// resolution so it stays crisp on Retina / 4K and mipmaps cleanly when tiny.

import { winterAtlas } from './winterArt.js';

export const ATLAS_W = 2048;
export const ATLAS_H = 1024;

// Plow design space: 64 × 36 units, facing right, wheels touching the ground at y = 34.
export const PLOW = {
  W: 64, H: 36, GROUND: 34,
  BLADE_FRONT: 63.5, BLADE_TOP: 12,
  wheels: [{ x: 13.5, y: 28 }, { x: 45, y: 28 }],
  WHEEL_R: 6,
  beacon: { x: 35.5, y: 2.6 },
  headlight: { x: 53.6, y: 16.6 },
  exhaust: { x: 26.3, y: 0.2 },
};
const PS = 8; // atlas pixels per plow design unit

function roundRect(g, x, y, w, h, r) {
  const rr = typeof r === 'number' ? [r, r, r, r] : r;
  g.beginPath();
  g.moveTo(x + rr[0], y);
  g.lineTo(x + w - rr[1], y);
  g.quadraticCurveTo(x + w, y, x + w, y + rr[1]);
  g.lineTo(x + w, y + h - rr[2]);
  g.quadraticCurveTo(x + w, y + h, x + w - rr[2], y + h);
  g.lineTo(x + rr[3], y + h);
  g.quadraticCurveTo(x, y + h, x, y + h - rr[3]);
  g.lineTo(x, y + rr[0]);
  g.quadraticCurveTo(x, y, x + rr[0], y);
  g.closePath();
}

function redPaint(g, y0, y1) {
  const gr = g.createLinearGradient(0, y0, 0, y1);
  gr.addColorStop(0, '#ff6a5c');
  gr.addColorStop(0.18, '#f2362c');
  gr.addColorStop(0.7, '#d11f22');
  gr.addColorStop(1, '#a5121a');
  return gr;
}

function seeded(seed) {
  let s = seed >>> 0;
  return () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
}

// ----------------------------------------------------------------------------------------- sprites
function drawFlake(g, w, h) {
  const cx = w / 2, cy = h / 2, r = w / 2;
  // faint shadow halo so flakes stay readable over white windows
  let gr = g.createRadialGradient(cx, cy + r * 0.12, 0, cx, cy + r * 0.12, r);
  gr.addColorStop(0, 'rgba(30,45,70,0.22)');
  gr.addColorStop(0.55, 'rgba(30,45,70,0.10)');
  gr.addColorStop(1, 'rgba(30,45,70,0)');
  g.fillStyle = gr;
  g.fillRect(0, 0, w, h);
  gr = g.createRadialGradient(cx, cy, 0, cx, cy, r * 0.62);
  gr.addColorStop(0, 'rgba(255,255,255,1)');
  gr.addColorStop(0.45, 'rgba(250,253,255,0.95)');
  gr.addColorStop(0.8, 'rgba(240,247,255,0.45)');
  gr.addColorStop(1, 'rgba(240,247,255,0)');
  g.fillStyle = gr;
  g.fillRect(0, 0, w, h);
}

function drawBokeh(g, w, h) {
  const cx = w / 2, cy = h / 2, r = w / 2;
  const gr = g.createRadialGradient(cx, cy, 0, cx, cy, r);
  gr.addColorStop(0, 'rgba(255,255,255,0.9)');
  gr.addColorStop(0.5, 'rgba(255,255,255,0.55)');
  gr.addColorStop(0.82, 'rgba(255,255,255,0.18)');
  gr.addColorStop(1, 'rgba(255,255,255,0)');
  g.fillStyle = gr;
  g.fillRect(0, 0, w, h);
}

function drawCrystal(g, w, h, variant) {
  const cx = w / 2, cy = h / 2, R = w * 0.43;
  const rnd = seeded(97 + variant * 31);
  const branches = [];
  const nb = 2 + variant;
  for (let i = 0; i < nb; i++) {
    branches.push({ at: 0.28 + (i / nb) * 0.55 + rnd() * 0.05, len: (0.36 - i * 0.07 + rnd() * 0.06) * R, ang: (variant === 2 ? 45 : 58) * Math.PI / 180 });
  }
  const arms = (stroke, width, offY) => {
    g.save();
    g.translate(cx, cy + offY);
    g.strokeStyle = stroke;
    g.lineWidth = width;
    g.lineCap = 'round';
    for (let k = 0; k < 6; k++) {
      g.save();
      g.rotate((k * Math.PI) / 3);
      g.beginPath();
      g.moveTo(0, 0);
      g.lineTo(0, -R);
      for (const b of branches) {
        const y = -R * b.at;
        g.moveTo(0, y);
        g.lineTo(Math.sin(b.ang) * b.len, y - Math.cos(b.ang) * b.len);
        g.moveTo(0, y);
        g.lineTo(-Math.sin(b.ang) * b.len, y - Math.cos(b.ang) * b.len);
      }
      g.stroke();
      if (variant === 1) {
        g.beginPath();
        g.arc(0, -R * 0.98, width * 0.9, 0, Math.PI * 2);
        g.fillStyle = stroke;
        g.fill();
      }
      g.restore();
    }
    // hexagonal core
    g.beginPath();
    for (let k = 0; k < 6; k++) {
      const a = (k * Math.PI) / 3;
      g[k ? 'lineTo' : 'moveTo'](Math.sin(a) * R * 0.14, -Math.cos(a) * R * 0.14);
    }
    g.closePath();
    g.stroke();
    g.restore();
  };
  g.filter = 'blur(2.2px)';
  arms('rgba(25,40,70,0.30)', w * 0.05, w * 0.02);
  g.filter = 'blur(1.4px)';
  arms('rgba(255,255,255,0.85)', w * 0.06, 0);
  g.filter = 'none';
  arms('rgba(255,255,255,1)', w * 0.03, 0);
}

function drawClump(g, w, h, variant) {
  const rnd = seeded(5 + variant * 17);
  g.save();
  g.filter = 'blur(0.8px)';
  const blobs = [];
  for (let i = 0; i < 6; i++) {
    blobs.push({ x: w * (0.32 + rnd() * 0.36), y: h * (0.34 + rnd() * 0.34), r: w * (0.16 + rnd() * 0.12) });
  }
  // shadow
  g.fillStyle = 'rgba(30,45,75,0.28)';
  for (const b of blobs) { g.beginPath(); g.arc(b.x, b.y + w * 0.05, b.r, 0, Math.PI * 2); g.fill(); }
  const gr = g.createLinearGradient(0, h * 0.2, w * 0.3, h * 0.85);
  gr.addColorStop(0, '#ffffff');
  gr.addColorStop(0.6, '#f1f6fd');
  gr.addColorStop(1, '#c9d7ea');
  g.fillStyle = gr;
  for (const b of blobs) { g.beginPath(); g.arc(b.x, b.y, b.r, 0, Math.PI * 2); g.fill(); }
  g.restore();
}

function drawPuff(g, w, h) {
  const rnd = seeded(77);
  g.filter = 'blur(3px)';
  for (let i = 0; i < 7; i++) {
    const x = w * (0.32 + rnd() * 0.36), y = h * (0.32 + rnd() * 0.36), r = w * (0.18 + rnd() * 0.14);
    const gr = g.createRadialGradient(x, y, 0, x, y, r);
    gr.addColorStop(0, 'rgba(255,255,255,0.55)');
    gr.addColorStop(1, 'rgba(255,255,255,0)');
    g.fillStyle = gr;
    g.fillRect(0, 0, w, h);
  }
  g.filter = 'none';
}

function drawGlow(g, w, h) {
  const gr = g.createRadialGradient(w / 2, h / 2, 0, w / 2, h / 2, w / 2);
  gr.addColorStop(0, 'rgba(255,255,255,1)');
  gr.addColorStop(0.12, 'rgba(255,255,255,0.75)');
  gr.addColorStop(0.35, 'rgba(255,255,255,0.22)');
  gr.addColorStop(0.7, 'rgba(255,255,255,0.05)');
  gr.addColorStop(1, 'rgba(255,255,255,0)');
  g.fillStyle = gr;
  g.fillRect(0, 0, w, h);
}

function drawSparkle(g, w, h) {
  const cx = w / 2, cy = h / 2;
  g.filter = 'blur(0.6px)';
  const ray = (len, thick, rot) => {
    g.save();
    g.translate(cx, cy);
    g.rotate(rot);
    const gr = g.createLinearGradient(-len, 0, len, 0);
    gr.addColorStop(0, 'rgba(255,255,255,0)');
    gr.addColorStop(0.5, 'rgba(255,255,255,1)');
    gr.addColorStop(1, 'rgba(255,255,255,0)');
    g.fillStyle = gr;
    g.beginPath();
    g.moveTo(-len, 0); g.lineTo(0, -thick); g.lineTo(len, 0); g.lineTo(0, thick); g.closePath();
    g.fill();
    g.restore();
  };
  ray(w * 0.48, w * 0.045, 0);
  ray(w * 0.48, w * 0.045, Math.PI / 2);
  ray(w * 0.24, w * 0.03, Math.PI / 4);
  ray(w * 0.24, w * 0.03, -Math.PI / 4);
  g.filter = 'none';
  const gr = g.createRadialGradient(cx, cy, 0, cx, cy, w * 0.16);
  gr.addColorStop(0, 'rgba(255,255,255,1)');
  gr.addColorStop(1, 'rgba(255,255,255,0)');
  g.fillStyle = gr;
  g.fillRect(0, 0, w, h);
}

function drawShadow(g, w, h) {
  g.save();
  g.translate(w / 2, h / 2);
  g.scale(1, h / w);
  const gr = g.createRadialGradient(0, 0, 0, 0, 0, w / 2);
  gr.addColorStop(0, 'rgba(0,0,0,1)');
  gr.addColorStop(0.55, 'rgba(0,0,0,0.6)');
  gr.addColorStop(1, 'rgba(0,0,0,0)');
  g.fillStyle = gr;
  g.beginPath();
  g.arc(0, 0, w / 2, 0, Math.PI * 2);
  g.fill();
  g.restore();
}

function drawBeam(g, w, h) {
  g.save();
  g.filter = 'blur(6px)';
  const gr = g.createLinearGradient(0, 0, w, 0);
  gr.addColorStop(0, 'rgba(255,248,220,0.9)');
  gr.addColorStop(0.35, 'rgba(255,248,220,0.35)');
  gr.addColorStop(1, 'rgba(255,248,220,0)');
  g.fillStyle = gr;
  g.beginPath();
  g.moveTo(8, h * 0.44);
  g.lineTo(w - 6, h * 0.12);
  g.lineTo(w - 6, h * 0.92);
  g.lineTo(8, h * 0.56);
  g.closePath();
  g.fill();
  g.restore();
}

// ------------------------------------------------------------------------------------------ plow
function drawPlowBody(g) {
  g.save();
  g.scale(PS, PS);
  g.lineJoin = 'round';
  g.lineCap = 'round';
  const outline = 'rgba(110,10,16,0.9)';

  // chassis
  g.fillStyle = '#23272e';
  roundRect(g, 4.5, 23.2, 51.5, 5.6, 1.6);
  g.fill();
  g.fillStyle = 'rgba(255,255,255,0.08)';
  g.fillRect(5.5, 23.6, 49.5, 0.6);

  // exhaust stack (behind the cab)
  const ex = g.createLinearGradient(25.4, 0, 27.4, 0);
  ex.addColorStop(0, '#8e98a5'); ex.addColorStop(0.45, '#eef2f6'); ex.addColorStop(1, '#6f7884');
  g.fillStyle = ex;
  roundRect(g, 25.5, 0.9, 1.7, 11, 0.5);
  g.fill();
  g.fillStyle = '#2a2f36';
  roundRect(g, 25.2, 0.2, 2.3, 1.3, 0.4);
  g.fill();

  // rear salt-spreader box
  g.fillStyle = redPaint(g, 8.5, 25);
  roundRect(g, 3.6, 8.6, 23.4, 16.2, [2.2, 1.2, 1.2, 2.2]);
  g.fill();
  g.strokeStyle = outline; g.lineWidth = 0.45; g.stroke();
  // box ribs
  g.strokeStyle = 'rgba(120,8,14,0.55)'; g.lineWidth = 0.55;
  for (const x of [9.2, 14.6, 20]) { g.beginPath(); g.moveTo(x, 11.4); g.lineTo(x, 22.8); g.stroke(); }
  g.strokeStyle = 'rgba(255,180,170,0.45)'; g.lineWidth = 0.35;
  for (const x of [9.7, 15.1, 20.5]) { g.beginPath(); g.moveTo(x, 11.6); g.lineTo(x, 22.6); g.stroke(); }
  // top rim
  g.fillStyle = '#b3151c';
  roundRect(g, 3.2, 8.2, 24.2, 2.4, 1.1);
  g.fill();
  g.fillStyle = 'rgba(255,255,255,0.35)';
  roundRect(g, 4.2, 8.45, 22, 0.55, 0.3);
  g.fill();
  // snow cap on the box (it's been out in the weather!)
  const sc = g.createLinearGradient(0, 4.5, 0, 9.5);
  sc.addColorStop(0, '#ffffff'); sc.addColorStop(1, '#dbe6f4');
  g.fillStyle = sc;
  g.beginPath();
  g.moveTo(3.4, 9.4);
  g.bezierCurveTo(3.6, 6.4, 7.5, 5.6, 9.6, 6.6);
  g.bezierCurveTo(11.5, 4.6, 16.4, 4.9, 17.6, 6.5);
  g.bezierCurveTo(19.8, 5.2, 25.2, 5.9, 26.8, 8.6);
  g.quadraticCurveTo(27.4, 9.6, 26.4, 9.9);
  g.lineTo(4.4, 9.9);
  g.quadraticCurveTo(3.2, 9.9, 3.4, 9.4);
  g.closePath();
  g.fill();
  g.strokeStyle = 'rgba(80,105,140,0.35)'; g.lineWidth = 0.3; g.stroke();
  // drips over the rim
  g.fillStyle = '#f4f8fd';
  for (const [x, d] of [[6.2, 1.6], [12.8, 2.2], [21.5, 1.3]]) {
    g.beginPath(); g.ellipse(x, 10 + d * 0.3, 0.8, d * 0.6, 0, 0, Math.PI * 2); g.fill();
  }
  // tail light
  g.fillStyle = '#ff2a1a';
  roundRect(g, 3.1, 12.2, 1.2, 3.2, 0.4); g.fill();
  g.fillStyle = 'rgba(255,220,200,0.8)';
  g.fillRect(3.3, 12.6, 0.4, 1.2);
  // side marker
  g.fillStyle = '#ffae1a';
  roundRect(g, 23.2, 19.2, 2.2, 1, 0.4); g.fill();

  // cab
  g.fillStyle = redPaint(g, 3.5, 25);
  g.beginPath();
  g.moveTo(27, 24.8);
  g.lineTo(27, 6.4);
  g.quadraticCurveTo(27, 4, 29.6, 4);
  g.lineTo(39.6, 4);
  g.quadraticCurveTo(41.4, 4, 42.4, 5.6);
  g.lineTo(45.2, 10.8);
  g.quadraticCurveTo(46.2, 12.6, 46.2, 15);
  g.lineTo(46.2, 24.8);
  g.closePath();
  g.fill();
  g.strokeStyle = outline; g.lineWidth = 0.45; g.stroke();
  // roof highlight
  g.strokeStyle = 'rgba(255,255,255,0.55)'; g.lineWidth = 0.45;
  g.beginPath(); g.moveTo(28, 5.6); g.quadraticCurveTo(28.4, 4.6, 29.8, 4.55); g.lineTo(39.4, 4.55); g.stroke();

  // window
  const glass = g.createLinearGradient(30, 6, 44, 15);
  glass.addColorStop(0, '#d9f1ff'); glass.addColorStop(0.5, '#8fc9ee'); glass.addColorStop(1, '#4f8fc4');
  g.fillStyle = glass;
  g.beginPath();
  g.moveTo(30.4, 6.6);
  g.lineTo(39.4, 6.6);
  g.quadraticCurveTo(40.4, 6.6, 41, 7.5);
  g.lineTo(43.6, 12.2);
  g.quadraticCurveTo(44.2, 13.4, 44.2, 14.6);
  g.lineTo(44.2, 15.2);
  g.lineTo(30.4, 15.2);
  g.closePath();
  g.fill();
  g.strokeStyle = '#2b2f36'; g.lineWidth = 0.6; g.stroke();
  // B-pillar
  g.fillStyle = '#c11a1f';
  g.fillRect(36.6, 6.7, 1, 8.4);
  // reflections
  g.save();
  g.clip();
  g.fillStyle = 'rgba(255,255,255,0.55)';
  g.beginPath(); g.moveTo(31.5, 15.2); g.lineTo(34.2, 6.6); g.lineTo(35.6, 6.6); g.lineTo(32.9, 15.2); g.closePath(); g.fill();
  g.fillStyle = 'rgba(255,255,255,0.3)';
  g.beginPath(); g.moveTo(38.6, 15.2); g.lineTo(41.4, 6.6); g.lineTo(42, 6.6); g.lineTo(39.2, 15.2); g.closePath(); g.fill();
  g.restore();

  // door seam + handle + logo
  g.strokeStyle = 'rgba(110,10,16,0.65)'; g.lineWidth = 0.4;
  g.beginPath(); g.moveTo(30.4, 16.4); g.lineTo(30.4, 23.8); g.lineTo(44.6, 23.8); g.stroke();
  g.fillStyle = '#e9edf2';
  roundRect(g, 32, 17.2, 2.8, 0.8, 0.35); g.fill();
  // snowflake emblem
  g.save();
  g.translate(39.4, 19.9);
  g.strokeStyle = '#ffffff'; g.lineWidth = 0.45;
  for (let k = 0; k < 3; k++) {
    g.rotate(Math.PI / 3);
    g.beginPath(); g.moveTo(0, -2.1); g.lineTo(0, 2.1); g.stroke();
    g.beginPath(); g.moveTo(-0.6, -1.5); g.lineTo(0, -1.0); g.lineTo(0.6, -1.5); g.stroke();
    g.beginPath(); g.moveTo(-0.6, 1.5); g.lineTo(0, 1.0); g.lineTo(0.6, 1.5); g.stroke();
  }
  g.restore();

  // hood / engine
  g.fillStyle = redPaint(g, 13.5, 25);
  g.beginPath();
  g.moveTo(46, 13.6);
  g.lineTo(52.4, 14);
  g.quadraticCurveTo(54.4, 14.3, 54.6, 16.4);
  g.lineTo(54.6, 24.8);
  g.lineTo(46, 24.8);
  g.closePath();
  g.fill();
  g.strokeStyle = outline; g.lineWidth = 0.45; g.stroke();
  g.strokeStyle = 'rgba(255,255,255,0.5)'; g.lineWidth = 0.4;
  g.beginPath(); g.moveTo(46.6, 14.25); g.lineTo(52.2, 14.6); g.stroke();
  // grille
  g.fillStyle = '#1e2228';
  roundRect(g, 52.7, 18.2, 1.9, 5.4, 0.4); g.fill();
  g.strokeStyle = 'rgba(200,210,220,0.6)'; g.lineWidth = 0.25;
  for (let y = 19; y < 23.4; y += 1.1) { g.beginPath(); g.moveTo(52.9, y); g.lineTo(54.4, y); g.stroke(); }
  // headlight
  const hl = g.createRadialGradient(53.6, 16.4, 0, 53.6, 16.6, 1.5);
  hl.addColorStop(0, '#ffffff'); hl.addColorStop(0.6, '#fff2b8'); hl.addColorStop(1, '#e0b54a');
  g.fillStyle = hl;
  g.beginPath(); g.arc(53.6, 16.6, 1.35, 0, Math.PI * 2); g.fill();
  g.strokeStyle = '#6b5a2a'; g.lineWidth = 0.25; g.stroke();

  // beacon
  g.fillStyle = '#2a2f36';
  roundRect(g, 33.2, 3.1, 4.6, 1.2, 0.4); g.fill();
  const bc = g.createRadialGradient(35, 1.8, 0, 35.5, 2.6, 2.4);
  bc.addColorStop(0, '#fff6c8'); bc.addColorStop(0.35, '#ffc23a'); bc.addColorStop(1, '#e07800');
  g.fillStyle = bc;
  g.beginPath(); g.arc(35.5, 3.2, 2.05, Math.PI, 0); g.closePath(); g.fill();

  // wheel arches
  g.fillStyle = '#16191e';
  for (const wpos of PLOW.wheels) {
    g.beginPath(); g.arc(wpos.x, wpos.y, 7.2, Math.PI, 0); g.lineTo(wpos.x + 7.2, 28.8); g.lineTo(wpos.x - 7.2, 28.8); g.closePath(); g.fill();
  }
  // mud flap
  g.fillStyle = '#1b1e23';
  roundRect(g, 21.6, 24, 1.4, 6.6, 0.4); g.fill();

  // blade arm
  g.fillStyle = '#3a414b';
  roundRect(g, 54, 20.4, 4.6, 2.2, 0.6); g.fill();
  roundRect(g, 54, 25.2, 4.6, 1.8, 0.6); g.fill();
  g.strokeStyle = '#8a95a3'; g.lineWidth = 0.6;
  g.beginPath(); g.moveTo(55, 21.5); g.lineTo(57.6, 16.8); g.stroke();

  // blade (curved moldboard)
  const bl = g.createLinearGradient(56.5, 0, 64, 0);
  bl.addColorStop(0, '#2b323c'); bl.addColorStop(0.45, '#5b6878'); bl.addColorStop(0.75, '#8b99aa'); bl.addColorStop(1, '#3a434f');
  g.fillStyle = bl;
  g.beginPath();
  g.moveTo(57, 12.6);
  g.lineTo(62.6, 11.8);
  g.quadraticCurveTo(64, 11.7, 63.6, 13);
  g.quadraticCurveTo(59.6, 21.5, 63.4, 32.4);
  g.quadraticCurveTo(63.8, 33.8, 62.4, 33.8);
  g.lineTo(57.4, 33.8);
  g.quadraticCurveTo(56.6, 33.8, 56.6, 33);
  g.lineTo(56.6, 13.2);
  g.quadraticCurveTo(56.6, 12.7, 57, 12.6);
  g.closePath();
  g.fill();
  g.strokeStyle = '#1a1e24'; g.lineWidth = 0.45; g.stroke();
  // blade face highlight
  g.strokeStyle = 'rgba(230,238,248,0.75)'; g.lineWidth = 0.55;
  g.beginPath(); g.moveTo(62.9, 13.2); g.quadraticCurveTo(59.2, 21.6, 62.7, 32.2); g.stroke();
  // hazard stripes on the top lip
  g.save();
  g.beginPath(); g.rect(56.8, 11.8, 7, 2.1); g.clip();
  g.fillStyle = '#ffcc1a'; g.fillRect(56.6, 11.6, 7.4, 2.5);
  g.fillStyle = '#1c1f24';
  for (let x = 54; x < 66; x += 2) { g.beginPath(); g.moveTo(x, 14); g.lineTo(x + 1, 14); g.lineTo(x + 2.4, 11.6); g.lineTo(x + 1.4, 11.6); g.closePath(); g.fill(); }
  g.restore();
  // cutting edge
  g.fillStyle = '#c9d2dc';
  roundRect(g, 57.2, 32.6, 6.3, 1.2, 0.4); g.fill();
  // bolts
  g.fillStyle = '#cfd8e2';
  for (const y of [16.5, 22.5, 28.5]) { g.beginPath(); g.arc(57.6, y, 0.45, 0, Math.PI * 2); g.fill(); }

  g.restore();
}

function drawWheel(g, w) {
  const c = w / 2;
  const s = w / 14; // 14 design units across
  g.save();
  g.translate(c, c);
  g.scale(s, s);
  // tire
  const tg = g.createRadialGradient(-1, -1.5, 1, 0, 0, 6.2);
  tg.addColorStop(0, '#3a414b'); tg.addColorStop(0.7, '#1f2329'); tg.addColorStop(1, '#0e1013');
  g.fillStyle = tg;
  g.beginPath(); g.arc(0, 0, 6, 0, Math.PI * 2); g.fill();
  // tread blocks
  g.fillStyle = '#0b0d10';
  for (let k = 0; k < 14; k++) {
    g.save(); g.rotate((k / 14) * Math.PI * 2);
    roundRect(g, -0.55, -6.15, 1.1, 1.25, 0.3); g.fill();
    g.restore();
  }
  // sidewall ring
  g.strokeStyle = 'rgba(255,255,255,0.10)'; g.lineWidth = 0.35;
  g.beginPath(); g.arc(0, 0, 4.4, 0, Math.PI * 2); g.stroke();
  // rim
  const rg = g.createLinearGradient(-3, -3, 3, 3);
  rg.addColorStop(0, '#f3f6f9'); rg.addColorStop(0.5, '#b8c2cd'); rg.addColorStop(1, '#7c8794');
  g.fillStyle = rg;
  g.beginPath(); g.arc(0, 0, 3.3, 0, Math.PI * 2); g.fill();
  g.fillStyle = '#d62a2a';
  g.beginPath(); g.arc(0, 0, 2.55, 0, Math.PI * 2); g.fill();
  // spokes / lug nuts (show rotation)
  g.fillStyle = '#eef2f6';
  for (let k = 0; k < 5; k++) {
    const a = (k / 5) * Math.PI * 2;
    g.beginPath(); g.arc(Math.cos(a) * 1.7, Math.sin(a) * 1.7, 0.42, 0, Math.PI * 2); g.fill();
  }
  g.fillStyle = '#2a2f36';
  g.beginPath(); g.arc(0, 0, 0.9, 0, Math.PI * 2); g.fill();
  g.fillStyle = 'rgba(255,255,255,0.7)';
  g.beginPath(); g.arc(-0.3, -0.3, 0.3, 0, Math.PI * 2); g.fill();
  g.restore();
}

// ------------------------------------------------------------------------------------------ build
export function buildAtlas() {
  const canvas = document.createElement('canvas');
  canvas.width = ATLAS_W;
  canvas.height = ATLAS_H;
  const g = canvas.getContext('2d');
  const regions = {};
  const put = (name, x, y, w, h, draw) => {
    g.save();
    g.beginPath(); g.rect(x, y, w, h); g.clip();
    g.translate(x, y);
    draw(g, w, h);
    g.restore();
    // half-texel inset avoids bleeding from neighbours
    regions[name] = { u0: (x + 0.5) / ATLAS_W, v0: (y + 0.5) / ATLAS_H, u1: (x + w - 0.5) / ATLAS_W, v1: (y + h - 0.5) / ATLAS_H, w, h };
  };

  put('plow', 0, 0, PLOW.W * PS, PLOW.H * PS, drawPlowBody);
  put('wheel', 540, 0, 112, 112, drawWheel);
  put('flake', 680, 0, 64, 64, drawFlake);
  put('bokeh', 760, 0, 96, 96, drawBokeh);
  put('crystal0', 880, 0, 128, 128, (gg, w, h) => drawCrystal(gg, w, h, 0));
  put('crystal1', 1030, 0, 128, 128, (gg, w, h) => drawCrystal(gg, w, h, 1));
  put('crystal2', 1180, 0, 128, 128, (gg, w, h) => drawCrystal(gg, w, h, 2));
  put('clump0', 1330, 0, 64, 64, (gg, w, h) => drawClump(gg, w, h, 0));
  put('clump1', 1410, 0, 64, 64, (gg, w, h) => drawClump(gg, w, h, 1));
  put('puff', 1490, 0, 128, 128, drawPuff);
  put('glow', 1640, 0, 128, 128, drawGlow);
  put('sparkle', 1790, 0, 96, 96, drawSparkle);
  put('shadow', 540, 140, 160, 48, drawShadow);
  put('beam', 720, 140, 256, 128, drawBeam);
  winterAtlas(put);
  return { canvas, regions };
}
export { drawPlowBody, drawWheel, PS };
