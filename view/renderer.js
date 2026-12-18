// WebGL2 renderer. Windows are drawn as depth-only occluders, so snow on a window that sits behind
// another window is hidden exactly where it should be – with one draw call and no CPU clipping.
import { compile, OCC_VS, OCC_FS, PILE_VS, PILE_FS, SPRITE_VS, SPRITE_FS, FROST_VS, ICE_FS, FROST_FS, DOCK_FS } from './gl.js';
import { buildAtlas } from './atlas.js';
import { inkTilePainter } from './dodoArt.js';

const SPRITE_FLOATS = 16;
const PILE_FLOATS = 7;
function floatsFromBase64(text) {
  if (!text) return new Float32Array(0);
  if (Uint8Array.fromBase64) return new Float32Array(Uint8Array.fromBase64(text).buffer);
  const bytes = atob(text);
  const out = new Uint8Array(bytes.length);
  for (let i = 0; i < bytes.length; i++) out[i] = bytes.charCodeAt(i);
  return new Float32Array(out.buffer);
}

export class SpriteBatch {
  constructor(cap) {
    this.cap = cap;
    this.data = new Float32Array(cap * SPRITE_FLOATS);
    this.n = 0;
  }
  reset() { this.n = 0; }
  push(x, y, w, h, rot, z, reg, r, g, b, a, lane) {
    if (this.n >= this.cap) return;
    const d = this.data, o = this.n++ * SPRITE_FLOATS;
    d[o] = x; d[o + 1] = y; d[o + 2] = w; d[o + 3] = h;
    d[o + 4] = rot; d[o + 5] = z;
    d[o + 6] = reg.u0; d[o + 7] = reg.v0; d[o + 8] = reg.u1; d[o + 9] = reg.v1;
    d[o + 10] = r * a; d[o + 11] = g * a; d[o + 12] = b * a; d[o + 13] = a;
    d[o + 14] = lane?.[0] ?? -1e6; d[o + 15] = lane?.[1] ?? 1e6;
  }
}

export class Renderer {
  constructor(canvas) {
    this.canvas = canvas;
    const gl = canvas.getContext('webgl2', {
      alpha: true, premultipliedAlpha: true, antialias: false, depth: true, stencil: false,
      preserveDrawingBuffer: false, desynchronized: false, powerPreference: 'default',
    });
    if (!gl) throw new Error('WebGL2 unavailable');
    this.gl = gl;
    this.dpr = 1;
    this.W = 1; this.H = 1;
    this.time = 0;
    this.light = 0.5;

    this.occ = compile(gl, OCC_VS, OCC_FS, 'occ');
    this.pile = compile(gl, PILE_VS, PILE_FS, 'pile');
    this.sprite = compile(gl, SPRITE_VS, SPRITE_FS, 'sprite');
    this.ice = compile(gl, FROST_VS, ICE_FS, 'ice');
    this.iceTexture = gl.createTexture();
    this.iceBuffer = gl.createFramebuffer();
    this.frost = compile(gl, FROST_VS, FROST_FS, 'frost');
    this.dock = compile(gl, FROST_VS, DOCK_FS, 'dock');

    // atlas
    const { canvas: atlas, regions } = buildAtlas();
    this.reg = regions;
    this.texRegs = [regions.flake, regions.crystal0, regions.crystal1, regions.crystal2, regions.bokeh, regions.clump0, regions.clump1];
    this.tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, this.tex);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, atlas);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);

    // unit quad
    this.quad = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, this.quad);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-0.5, -0.5, 0.5, -0.5, -0.5, 0.5, 0.5, 0.5]), gl.STATIC_DRAW);

    // occluders
    this.occData = new Float32Array(3 * 6 * 256);
    this.occBuf = gl.createBuffer();
    this.occVao = gl.createVertexArray();
    gl.bindVertexArray(this.occVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.occBuf);
    this.occBytes = this.occData.byteLength;
    gl.bufferData(gl.ARRAY_BUFFER, this.occBytes, gl.DYNAMIC_DRAW);
    const la = gl.getAttribLocation(this.occ.p, 'a_pos');
    gl.enableVertexAttribArray(la);
    gl.vertexAttribPointer(la, 3, gl.FLOAT, false, 12, 0);

    // piles
    this.pileData = new Float32Array(PILE_FLOATS * 2 * 4096);
    this.pileBuf = gl.createBuffer();
    this.pileVao = gl.createVertexArray();
    gl.bindVertexArray(this.pileVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.pileBuf);
    this.pileBytes = this.pileData.byteLength;
    gl.bufferData(gl.ARRAY_BUFFER, this.pileBytes, gl.DYNAMIC_DRAW);
    const pa = gl.getAttribLocation(this.pile.p, 'a_pos');
    const pd = gl.getAttribLocation(this.pile.p, 'a_data');
    gl.enableVertexAttribArray(pa);
    gl.vertexAttribPointer(pa, 3, gl.FLOAT, false, PILE_FLOATS * 4, 0);
    gl.enableVertexAttribArray(pd);
    gl.vertexAttribPointer(pd, 4, gl.FLOAT, false, PILE_FLOATS * 4, 12);
    this.pileRanges = [];

    // sprites (instanced)
    this.batches = {
      back: new SpriteBatch(4000),
      ledge: new SpriteBatch(4096),
      front: new SpriteBatch(9000),
      add: new SpriteBatch(1500),
    };
    this.instBuf = gl.createBuffer();
    this.instCap = 9000;
    this.spriteVao = gl.createVertexArray();
    gl.bindVertexArray(this.spriteVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.quad);
    const sc = gl.getAttribLocation(this.sprite.p, 'a_corner');
    gl.enableVertexAttribArray(sc);
    gl.vertexAttribPointer(sc, 2, gl.FLOAT, false, 8, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.instBuf);
    gl.bufferData(gl.ARRAY_BUFFER, this.instCap * SPRITE_FLOATS * 4, gl.DYNAMIC_DRAW);
    const attr = (name, size, off) => {
      const loc = gl.getAttribLocation(this.sprite.p, name);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, size, gl.FLOAT, false, SPRITE_FLOATS * 4, off * 4);
      gl.vertexAttribDivisor(loc, 1);
    };
    attr('a_rect', 4, 0);
    attr('a_rotz', 2, 4);
    attr('a_uv', 4, 6);
    attr('a_color', 4, 10);
    attr('a_lane', 2, 14);

    // frost
    this.frostVao = gl.createVertexArray();
    gl.bindVertexArray(this.frostVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.quad);
    const fc = gl.getAttribLocation(this.frost.p, 'a_corner');
    gl.enableVertexAttribArray(fc);
    gl.vertexAttribPointer(fc, 2, gl.FLOAT, false, 8, 0);
    gl.bindVertexArray(null);

    gl.disable(gl.CULL_FACE);
    gl.clearColor(0, 0, 0, 0);
    gl.clearDepth(1);
  }

  resize(W, H, dpr) {
    if (this.W === W && this.H === H && this.dpr === dpr) return;
    this.W = W; this.H = H; this.dpr = dpr;
    const pw = Math.max(1, Math.round(W * dpr)), ph = Math.max(1, Math.round(H * dpr));
    if (this.canvas.width !== pw || this.canvas.height !== ph) {
      this.canvas.width = pw;
      this.canvas.height = ph;
    }
    this.canvas.style.width = W + 'px';
    this.canvas.style.height = H + 'px';
  }

  buildOccluders(windows) {
    const need = windows.length * 18;
    if (need > this.occData.length) this.occData = new Float32Array(need * 2);
    const d = this.occData;
    let o = 0;
    for (const w of windows) {
      const z = 0.02 + Math.min(w.z, 600) * 0.0015;
      const x0 = w.x, y0 = w.y, x1 = w.x + w.w, y1 = w.y + w.h;
      d[o++] = x0; d[o++] = y0; d[o++] = z;
      d[o++] = x1; d[o++] = y0; d[o++] = z;
      d[o++] = x0; d[o++] = y1; d[o++] = z;
      d[o++] = x1; d[o++] = y0; d[o++] = z;
      d[o++] = x1; d[o++] = y1; d[o++] = z;
      d[o++] = x0; d[o++] = y1; d[o++] = z;
    }
    return o / 3;
  }

  drawBatch(batch) {
    if (!batch.n) return;
    const gl = this.gl;
    if (batch.n > this.instCap) {
      this.instCap = batch.n * 2;
      gl.bindBuffer(gl.ARRAY_BUFFER, this.instBuf);
      gl.bufferData(gl.ARRAY_BUFFER, this.instCap * SPRITE_FLOATS * 4, gl.DYNAMIC_DRAW);
    }
    gl.bindBuffer(gl.ARRAY_BUFFER, this.instBuf);
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, batch.data, 0, batch.n * SPRITE_FLOATS);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, batch.n);
    this.draws++;
  }

  /** clip rect (DIP) → device pixels, rounded inward so not a single pixel lands on what it keeps out */
  clipPixels(clip) {
    const cw = this.canvas.width, ch = this.canvas.height;
    const sx = cw / this.W, sy = ch / this.H;
    const x0 = Math.max(0, Math.ceil(clip.x0 * sx - 0.01)), x1 = Math.min(cw, Math.floor(clip.x1 * sx + 0.01));
    const y0 = Math.max(0, Math.ceil(clip.y0 * sy - 0.01)), y1 = Math.min(ch, Math.floor(clip.y1 * sy + 0.01));
    return { x: x0, y: ch - Math.max(y0, y1), w: Math.max(0, x1 - x0), h: Math.max(0, y1 - y0) };
  }

  // 每屏只在可绘区域或画质变化时重建纹理，独立于 Retina 像素比。
  prepareIce(w, h, battery) {
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.iceTexture);
    if (this.iceW === w && this.iceH === h && this.iceBattery === battery) return;
    const scale = Math.min(battery ? 0.65 : 1, 2048 / Math.max(w, h));
    const width = Math.max(1, Math.round(w * scale)), height = Math.max(1, Math.round(h * scale));
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.iceBuffer);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.iceTexture, 0);
    gl.disable(gl.BLEND);
    gl.disable(gl.SCISSOR_TEST);
    gl.viewport(0, 0, width, height);
    gl.useProgram(this.ice.p);
    gl.uniform2f(this.ice.u.u_res, w, h);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    this.draws++;
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.enable(gl.BLEND);
    this.iceW = w; this.iceH = h; this.iceBattery = battery;
  }

  // ------------------------------------------------------------------ frame
  // clip: optional {x0,y0,x1,y1} in DIP. Nothing is drawn outside it (on Windows: the taskbar).
  render({ windows, piles, ranges, flakes, actors, frost, frostStatic, time, clip, dock, radius }) {
    const gl = this.gl;
    const W = this.W, H = this.H;
    this.draws = 0;
    const before = performance.now();
    const points = floatsFromBase64(flakes);
    this.pileData = floatsFromBase64(piles);
    this.decodeMs = performance.now() - before;
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.disable(gl.SCISSOR_TEST);
    gl.depthMask(true);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    const cp = clip ? this.clipPixels(clip) : null;
    if (cp) {
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(cp.x, cp.y, cp.w, cp.h);
    }

    // 1) occluders → depth only
    const occCount = this.buildOccluders(windows);
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    if (occCount) {
      gl.useProgram(this.occ.p);
      gl.uniform2f(this.occ.u.u_res, W, H);
      gl.colorMask(false, false, false, false);
      gl.bindVertexArray(this.occVao);
      gl.bindBuffer(gl.ARRAY_BUFFER, this.occBuf);
      if (this.occData.byteLength > this.occBytes) {
        this.occBytes = this.occData.byteLength;
        gl.bufferData(gl.ARRAY_BUFFER, this.occBytes, gl.DYNAMIC_DRAW);
      }
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, this.occData, 0, occCount * 3);
      gl.drawArrays(gl.TRIANGLES, 0, occCount);
      this.draws++;
      gl.colorMask(true, true, true, true);
    }
    gl.depthMask(false);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.useProgram(this.sprite.p);
    gl.uniform2f(this.sprite.u.u_res, W, H);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.tex);
    const { back, ledge, front, add } = this.batches;
    for (const batch of [back, ledge, front, add]) batch.reset();
    const regs = this.texRegs;
    for (let i = 0; i < points.length; i += 7) {
      const tex = points[i], x = points[i+1], y = points[i+2], size = points[i+3];
      const angle = points[i+4], z = points[i+5], alpha = points[i+6];
      if (tex === 9) back.push(x, y, size, size, angle, z, regs[0], 1, 1, 1, alpha);
      else if (tex === 10) front.push(x, y, size, size, angle, z, this.reg.sparkle, 1, .68, .12, alpha);
      else if (tex === 8) add.push(x, y, size, size, angle, z, this.reg.sparkle, .85, .94, 1, alpha);
      else if (tex === 7) front.push(x, y, size, size, angle, z, this.reg.puff, .86, .88, .92, alpha);
      else front.push(x, y, size, size, angle, z, regs[tex], 1, 1, 1, alpha);
    }
    for (const s of actors.sprites) {
      (s.add ? add : ledge).push(s.x, s.y, s.w, s.h, s.angle, s.z, this.reg[s.name], ...s.rgb, s.alpha, s.lane);
    }
    let bounds = null;
    if (actors.pose) {
      this.paintInk ??= inkTilePainter();
      bounds = this.paintInk(gl, actors.pose);
    }
    gl.uniform1i(this.sprite.u.u_tex, 0);
    gl.bindVertexArray(this.spriteVao);
    this.drawBatch(this.batches.back);
    this.pileRanges = ranges;
    const floats = this.pileData.length;
    if (floats) {
      gl.useProgram(this.pile.p);
      gl.uniform2f(this.pile.u.u_res, W, H);
      gl.uniform1f(this.pile.u.u_px, 1 / this.dpr);
      gl.uniform1f(this.pile.u.u_time, time);
      gl.uniform1f(this.pile.u.u_light, this.light);
      gl.bindVertexArray(this.pileVao);
      gl.bindBuffer(gl.ARRAY_BUFFER, this.pileBuf);
      if (this.pileData.byteLength > this.pileBytes) {
        this.pileBytes = this.pileData.byteLength;
        gl.bufferData(gl.ARRAY_BUFFER, this.pileBytes, gl.DYNAMIC_DRAW);
      }
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, this.pileData, 0, floats);
      const rr = this.pileRanges;
      for (let k = 0; k < rr.length; k += 2) {
        gl.drawArrays(gl.TRIANGLE_STRIP, rr[k], rr[k + 1]);
        this.draws++;
      }
    }

    // 4) plows, then flying snow
    gl.useProgram(this.sprite.p);
    gl.bindVertexArray(this.spriteVao);
    this.drawBatch(this.batches.ledge);
    this.drawBatch(this.batches.front);
    gl.blendFuncSeparate(gl.ONE, gl.ONE, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    this.drawBatch(this.batches.add);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);

    // 5) 每块屏幕独立使用裁剪后的工作区，避开 Windows 任务栏。
    if (Math.max(frost.amount, frost.weather) > 0.004 && (!cp || (cp.w > 0 && cp.h > 0))) {
      gl.disable(gl.DEPTH_TEST);
      gl.bindVertexArray(this.frostVao);
      const w = cp ? cp.w / this.dpr : W, h = cp ? cp.h / this.dpr : H;
      this.prepareIce(w, h, frostStatic);
      if (cp) {
        gl.enable(gl.SCISSOR_TEST);
        gl.viewport(cp.x, cp.y, cp.w, cp.h);
      } else gl.viewport(0, 0, this.canvas.width, this.canvas.height);
      gl.useProgram(this.frost.p);
      const u = this.frost.u;
      gl.uniform2f(u.u_res, w, h);
      gl.uniform1i(u.u_ice, 0);
      gl.uniform1f(u.u_amount, frost.amount);
      gl.uniform1f(u.u_weather, frost.weather);
      gl.uniform1f(u.u_spread, frost.spread);
      gl.uniform1f(u.u_thaw, frost.thaw);
      gl.uniform1f(u.u_time, frostStatic ? -1 : time);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      this.draws++;
      if (cp) gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    }
    gl.bindVertexArray(null);
    // 最后清除 Dock 实体，连同近景雪花、霜花、阴影和跨边精灵一起避让图标。
    if (dock) {
      const d = dock;
      const sx = this.canvas.width / W, sy = this.canvas.height / H;
      const x = Math.floor(d.x0 * sx), y = Math.ceil(d.y1 * sy);
      const w = Math.max(0, Math.ceil(d.x1 * sx) - x), h = Math.max(0, y - Math.floor(d.y0 * sy));
      gl.scissor(x, this.canvas.height - y, w, h);
      if (radius > 0) {
        gl.disable(gl.DEPTH_TEST);
        gl.viewport(x, this.canvas.height - y, w, h);
        gl.useProgram(this.dock.p);
        gl.uniform2f(this.dock.u.u_res, d.x1 - d.x0, d.y1 - d.y0);
        gl.uniform1f(this.dock.u.u_radius, radius);
        gl.blendFunc(gl.ZERO, gl.ONE_MINUS_SRC_ALPHA);
        gl.bindVertexArray(this.frostVao);
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
        this.draws++;
        gl.bindVertexArray(null);
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        gl.viewport(0, 0, this.canvas.width, this.canvas.height);
      } else gl.clear(gl.COLOR_BUFFER_BIT);
    }
    if (cp) gl.disable(gl.SCISSOR_TEST);
    return bounds;
  }
}
