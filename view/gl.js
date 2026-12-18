// Minimal WebGL2 helpers + all shaders.

export function compile(gl, vsSrc, fsSrc, name) {
  const sh = (type, src) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      const log = gl.getShaderInfoLog(s);
      throw new Error(`[${name}] shader compile failed: ${log}`);
    }
    return s;
  };
  const p = gl.createProgram();
  gl.attachShader(p, sh(gl.VERTEX_SHADER, vsSrc));
  gl.attachShader(p, sh(gl.FRAGMENT_SHADER, fsSrc));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(`[${name}] link failed: ${gl.getProgramInfoLog(p)}`);
  const u = {};
  const n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS);
  for (let i = 0; i < n; i++) {
    const info = gl.getActiveUniform(p, i);
    u[info.name] = gl.getUniformLocation(p, info.name);
  }
  return { p, u };
}

const COMMON = `
float hash12(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}
float vnoise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash12(i), hash12(i + vec2(1.0, 0.0)), u.x),
             mix(hash12(i + vec2(0.0, 1.0)), hash12(i + vec2(1.0, 1.0)), u.x), u.y);
}
float fbm(vec2 p) {
  float a = 0.5, s = 0.0;
  for (int i = 0; i < 5; i++) { s += a * vnoise(p); p = p * 2.03 + vec2(17.1, 9.2); a *= 0.5; }
  return s;
}
`;

// ---------------------------------------------------------------- occluders (depth only)
export const OCC_VS = `#version 300 es
in vec3 a_pos;
uniform vec2 u_res;
void main() {
  vec2 c = a_pos.xy / u_res * 2.0 - 1.0;
  gl_Position = vec4(c.x, -c.y, a_pos.z * 2.0 - 1.0, 1.0);
}`;
export const OCC_FS = `#version 300 es
precision mediump float;
out vec4 o;
void main() { o = vec4(0.0); }`;

// ---------------------------------------------------------------- snow piles
// a_pos.xy: DIP position, a_pos.z: depth
// a_data: x = distance below the snow surface (negative = above), y = pile thickness,
//         z = surface slope, w = roof-local x (anchors grain/sparkles to the window)
export const PILE_VS = `#version 300 es
in vec3 a_pos;
in vec4 a_data;
uniform vec2 u_res;
out float v_d;
out float v_h;
out float v_slope;
out vec2 v_anchor;
void main() {
  vec2 c = a_pos.xy / u_res * 2.0 - 1.0;
  gl_Position = vec4(c.x, -c.y, a_pos.z * 2.0 - 1.0, 1.0);
  v_d = a_data.x;
  v_h = a_data.y;
  v_slope = a_data.z;
  v_anchor = vec2(a_data.w, a_data.y - a_data.x);
}`;
export const PILE_FS = `#version 300 es
precision highp float;
in float v_d;
in float v_h;
in float v_slope;
in vec2 v_anchor;
uniform float u_px;
uniform float u_time;
uniform float u_light;   // 0 = dark backgrounds assumed, 1 = boost contrast
out vec4 o;
${COMMON}
void main() {
  float h = v_h;
  float d = v_d;
  float present = smoothstep(0.05, 0.9, h);
  float aaTop = max(u_px * 0.9, fwidth(d) * 0.75);
  float aaBot = max(u_px * 0.6, fwidth(d - h) * 0.75);
  float top = smoothstep(-aaTop, aaTop, d);
  float inside = 1.0 - smoothstep(h - aaBot, h + aaBot, d);
  float snowA = top * inside * present;

  // body shading: bright crust on top, cool blue-grey toward the ledge
  float t = clamp(d / max(h, 1.5), 0.0, 1.0);
  vec3 crust = vec3(1.0, 1.0, 1.0);
  vec3 deep  = vec3(0.80, 0.86, 0.95);
  vec3 col = mix(crust, deep, smoothstep(0.05, 1.0, t) * 0.62);
  // fake lighting from the surface slope (light from the upper left)
  // (only near the crust, or tall drifts get vertical streaks)
  col += clamp(-v_slope, -1.5, 1.5) * 0.05 * (1.0 - smoothstep(5.0, 34.0, d));
  // soft subsurface glow just under the crust
  col += vec3(0.02, 0.03, 0.05) * (1.0 - smoothstep(1.0, 5.0, d));
  // ambient occlusion where the snow meets the window
  col *= 1.0 - 0.14 * smoothstep(h - 3.5, h, d) * smoothstep(1.0, 5.0, h);
  // powdery grain, anchored to the window so it never swims
  float g = fbm(v_anchor * vec2(0.55, 0.75));
  col *= 0.955 + 0.06 * g;
  // crisp rim light right at the surface
  float rim = 1.0 - smoothstep(0.0, 1.7, d);
  col = mix(col, vec3(1.0), rim * 0.55);

  // glints: tiny cells that twinkle at their own rate
  vec2 cell = floor(v_anchor / 2.2);
  float r = hash12(cell);
  float tw = max(0.0, sin(u_time * (1.2 + r * 2.8) + r * 73.0));
  float sp = step(0.978, r) * pow(tw, 18.0);
  vec2 f = fract(v_anchor / 2.2) - 0.5;
  sp *= smoothstep(0.42, 0.0, length(f));
  sp *= 1.0 - smoothstep(0.5, 8.0, d);
  col += vec3(0.85, 0.95, 1.0) * sp * 1.6;

  // definition on light backgrounds: a whisper-thin cool halo above the crust
  float halo = (1.0 - top) * smoothstep(-2.4, -0.2, d) * present * (0.10 + 0.10 * u_light);
  // soft contact shadow cast onto the window just below the snow
  float below = d - h;
  float sh = below > 0.0 ? 1.0 - smoothstep(0.0, 5.5, below) : 0.0;
  sh = sh * sh * 0.30 * smoothstep(0.5, 6.0, h);
  float shadowA = max(halo, sh);
  vec3 shadowC = vec3(0.10, 0.14, 0.22);

  float a = snowA + shadowA * (1.0 - snowA);
  vec3 c = col * snowA + shadowC * shadowA * (1.0 - snowA);
  o = vec4(c, a);
}`;

// ---------------------------------------------------------------- instanced sprites
export const SPRITE_VS = `#version 300 es
in vec2 a_corner;
in vec4 a_rect;     // x, y, w, h  (center + size, DIP; negative w mirrors)
in vec2 a_rotz;     // rotation, depth
in vec4 a_uv;       // u0 v0 u1 v1
in vec4 a_color;    // premultiplied tint
in vec2 a_lane;
out highp vec2 v_edge;
uniform vec2 u_res;
out vec2 v_uv;
out vec4 v_color;
void main() {
  vec2 c = a_corner * a_rect.zw;
  float s = sin(a_rotz.x), k = cos(a_rotz.x);
  vec2 p = vec2(c.x * k - c.y * s, c.x * s + c.y * k) + a_rect.xy;
  vec2 cl = p / u_res * 2.0 - 1.0;
  gl_Position = vec4(cl.x, -cl.y, a_rotz.y * 2.0 - 1.0, 1.0);
  v_uv = mix(a_uv.xy, a_uv.zw, a_corner + 0.5);
  v_color = a_color;
  v_edge = vec2(p.x - a_lane.x, a_lane.y - p.x);
}`;
export const SPRITE_FS = `#version 300 es
precision mediump float;
in vec2 v_uv;
in vec4 v_color;
in highp vec2 v_edge;
uniform sampler2D u_tex;
out vec4 o;
void main() {
  if (min(v_edge.x, v_edge.y) < 0.0) discard;
  o = texture(u_tex, v_uv) * v_color;
}`;

// ---------------------------------------------------------------- frost creeping in from the corners
export const FROST_VS = `#version 300 es
layout(location = 0) in vec2 a_corner;
uniform vec2 u_res;
out vec2 v_p;
void main() {
  v_p = (a_corner + 0.5) * u_res;
  gl_Position = vec4(a_corner * 2.0 * vec2(1.0, -1.0), 0.0, 1.0);
}`;

// 与承雪面共用上圆角；只清除实体内部，保留沿弧滚下的雪。
export const DOCK_FS = `#version 300 es
precision highp float;
in vec2 v_p;
uniform vec2 u_res;
uniform float u_radius;
out vec4 o;
void main() {
  vec2 d = max(vec2(0.0), vec2(u_radius - min(v_p.x, u_res.x - v_p.x), u_radius - v_p.y));
  float edge = u_radius - length(d);
  o = vec4(0.0, 0.0, 0.0, smoothstep(-0.5, 0.0, edge));
}`;
export const FROST_FS = `#version 300 es
precision highp float;
in vec2 v_p;
uniform vec2 u_res;
uniform float u_amount;
uniform float u_time;
out vec4 o;
${COMMON}
void main() {
  vec2 p = v_p;
  float m = min(u_res.x, u_res.y);
  // nearest corner
  vec2 c = vec2(p.x < u_res.x * 0.5 ? 0.0 : u_res.x, p.y < u_res.y * 0.5 ? 0.0 : u_res.y);
  vec2 v = p - c;
  float r = length(v) / m;
  vec2 q = min(p, u_res - p) / m;
  float edgeD = min(q.x, q.y);
  float n = fbm(p / 85.0);
  float reach = u_amount * 0.36;
  float rr = r + (n - 0.5) * 0.14;
  float cornerMask = 1.0 - smoothstep(reach * 0.62, reach, rr);
  float edgeReach = u_amount * 0.035;
  float edgeMask = 1.0 - smoothstep(edgeReach * 0.3, edgeReach + 0.004, edgeD + (n - 0.5) * 0.025);
  float mask = max(cornerMask, edgeMask * 0.85);
  if (mask <= 0.002) discard;

  // ice needles radiating from the corner
  float ang = atan(v.y, v.x);
  float lr = log(length(v) + 12.0);
  float nd = vnoise(vec2(ang * 34.0, lr * 2.2)) * 0.65 + vnoise(vec2(ang * 90.0, lr * 5.0)) * 0.35;
  float needles = pow(1.0 - abs(nd * 2.0 - 1.0), 12.0);
  // feathery dendrites
  vec2 wp = p / 26.0 + vec2(fbm(p / 64.0), fbm(p / 64.0 + 7.3)) * 2.2;
  float f = fbm(wp);
  float feathers = pow(1.0 - abs(f * 2.0 - 1.0), 11.0);
  float fine = pow(1.0 - abs(vnoise(p / 2.6 + f * 3.0) * 2.0 - 1.0), 16.0);
  float dense = 1.0 - smoothstep(0.0, max(reach, 0.001), rr);
  float haze = 0.05 + 0.20 * dense * dense;
  float a = mask * (haze + 0.42 * feathers + 0.32 * needles * (0.3 + dense) + 0.12 * fine);
  vec3 col = mix(vec3(0.78, 0.89, 1.0), vec3(1.0), clamp(feathers + needles * 0.6 + fine, 0.0, 1.0));
  float g = hash12(floor(p / 2.5));
  float glint = step(0.994, g) * pow(max(0.0, sin(u_time * (0.8 + g * 2.0) + g * 40.0)), 16.0) * mask;
  col += glint * 1.2;
  a = clamp(a + glint * 0.5, 0.0, 0.78);
  o = vec4(col * a, a);
}`;
