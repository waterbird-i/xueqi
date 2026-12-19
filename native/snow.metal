#include <metal_stdlib>
using namespace metal;

// 与 Rust 顶点和 WebGL 画笔共用逻辑坐标。Metal 的深度已在 [0,1] 内。
struct Uniforms {
    float2 res;
    float px, time, amount, weather, spread, thaw, radius, pad;
};
struct Vertex {
    float4 position [[position]];
    float4 data;
    float2 uv;
    float2 edge;
};
constant float2 corners[] = {{-.5,-.5},{.5,-.5},{-.5,.5},{.5,.5}};
float4 project(float2 p, float z, float2 res) {
    return float4((p / res * 2.0 - 1.0) * float2(1,-1), z, 1);
}
vertex Vertex cover(uint i [[vertex_id]], device const packed_float3 *p [[buffer(0)]],
                    constant Uniforms &u [[buffer(1)]]) {
    float3 point = p[i];
    return {project(point.xy, point.z, u.res), {}, {}, {}};
}
fragment float4 emptyPixel() { return 0; }

vertex Vertex pile(uint i [[vertex_id]], device const float *raw [[buffer(0)]],
                   constant Uniforms &u [[buffer(1)]]) {
    device const float *p = raw + i * 7;
    return {project(float2(p[0],p[1]), p[2], u.res),
            float4(p[3],p[4],p[5],0), float2(p[6],p[4]-p[3]), {}};
}
struct Sprite {
    float4 rect;
    float2 rotationDepth;
    float2 uv0, uv1;
    packed_float4 color;
    float2 lane;
};
vertex Vertex sprite(uint i [[vertex_id]], uint instance [[instance_id]],
                     device const Sprite *sprites [[buffer(0)]], constant Uniforms &u [[buffer(1)]]) {
    Sprite a = sprites[instance];
    float2 c = corners[i] * a.rect.zw;
    float s = sin(a.rotationDepth.x), k = cos(a.rotationDepth.x);
    float2 p = float2(c.x*k-c.y*s,c.x*s+c.y*k) + a.rect.xy;
    return {project(p,a.rotationDepth.y,u.res),float4(a.color),
            mix(a.uv0,a.uv1,corners[i]+0.5),float2(p.x-a.lane.x,a.lane.y-p.x)};
}
fragment float4 textured(Vertex v [[stage_in]], texture2d<float> atlas [[texture(0)]]) {
    if (min(v.edge.x, v.edge.y)<0) discard_fragment();
    constexpr sampler linearMip(filter::linear, mip_filter::linear, address::clamp_to_edge);
    return atlas.sample(linearMip, v.uv) * v.data;
}
vertex Vertex screenQuad(uint i [[vertex_id]], constant Uniforms &u [[buffer(1)]]) {
    return {float4(corners[i]*float2(2,-2),0,1), {}, (corners[i]+0.5)*u.res, {}};
}

float hash12(float2 p) {
  float3 p3 = fract(float3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}
float vnoise(float2 p) {
  float2 i = floor(p), f = fract(p);
  float2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash12(i), hash12(i + float2(1.0, 0.0)), u.x),
             mix(hash12(i + float2(0.0, 1.0)), hash12(i + float2(1.0, 1.0)), u.x), u.y);
}
float fbm(float2 p) {
  float a = 0.5, s = 0.0;
  for (int i = 0; i < 5; i++) { s += a * vnoise(p); p = p * 2.03 + float2(17.1, 9.2); a *= 0.5; }
  return s;
}


float cornerMask(float amount, float r, float edge, float noise) {
  float reach = max(0.001, amount * 0.36);
  float corners = 1.0 - smoothstep(reach * 0.62, reach, r + noise * 0.14);
  float rim = amount * 0.035;
  float border = 1.0 - smoothstep(rim * 0.3, rim + 0.004, edge + noise * 0.025);
  return max(corners, border * 0.85) * smoothstep(0.0, 0.1, amount);
}

fragment float4 snow(Vertex v [[stage_in]], constant Uniforms &u [[buffer(1)]]) {
  float h = v.data.y;
  float d = v.data.x;
  float present = smoothstep(0.05, 0.9, h);
  float aaTop = max(u.px * 0.9, fwidth(d) * 0.75);
  float aaBot = max(u.px * 0.6, fwidth(d - h) * 0.75);
  float top = smoothstep(-aaTop, aaTop, d);
  float inside = 1.0 - smoothstep(h - aaBot, h + aaBot, d);
  float snowA = top * inside * present;

  // body shading: bright crust on top, cool blue-grey toward the ledge
  float t = clamp(d / max(h, 1.5), 0.0, 1.0);
  float3 crust = float3(1.0, 1.0, 1.0);
  float3 deep  = float3(0.80, 0.86, 0.95);
  float3 col = mix(crust, deep, smoothstep(0.05, 1.0, t) * 0.62);
  // fake lighting from the surface slope (light from the upper left)
  // (only near the crust, or tall drifts get vertical streaks)
  col += clamp(-v.data.z, -1.5, 1.5) * 0.05 * (1.0 - smoothstep(5.0, 34.0, d));
  // soft subsurface glow just under the crust
  col += float3(0.02, 0.03, 0.05) * (1.0 - smoothstep(1.0, 5.0, d));
  // ambient occlusion where the snow meets the window
  col *= 1.0 - 0.14 * smoothstep(h - 3.5, h, d) * smoothstep(1.0, 5.0, h);
  // powdery grain, anchored to the window so it never swims
  float g = fbm(v.uv * float2(0.55, 0.75));
  col *= 0.955 + 0.06 * g;
  // crisp rim light right at the surface
  float rim = 1.0 - smoothstep(0.0, 1.7, d);
  col = mix(col, float3(1.0), rim * 0.55);

  // glints: tiny cells that twinkle at their own rate
  float2 cell = floor(v.uv / 2.2);
  float r = hash12(cell);
  float tw = max(0.0, sin(u.time * (1.2 + r * 2.8) + r * 73.0));
  float sp = step(0.978, r) * pow(tw, 18.0);
  float2 f = fract(v.uv / 2.2) - 0.5;
  sp *= smoothstep(0.42, 0.0, length(f));
  sp *= 1.0 - smoothstep(0.5, 8.0, d);
  col += float3(0.85, 0.95, 1.0) * sp * 1.6;

  // definition on light backgrounds: a whisper-thin cool halo above the crust
  float halo = (1.0 - top) * smoothstep(-2.4, -0.2, d) * present * (0.10 + 0.10 * 0.5);
  // soft contact shadow cast onto the window just below the snow
  float below = d - h;
  float sh = below > 0.0 ? 1.0 - smoothstep(0.0, 5.5, below) : 0.0;
  sh = sh * sh * 0.30 * smoothstep(0.5, 6.0, h);
  float shadowA = max(halo, sh);
  float3 shadowC = float3(0.10, 0.14, 0.22);

  float a = snowA + shadowA * (1.0 - snowA);
  float3 c = col * snowA + shadowC * shadowA * (1.0 - snowA);
  return float4(c, a);
}

fragment float4 dock(Vertex v [[stage_in]], constant Uniforms &u [[buffer(1)]]) {
  float2 d = max(float2(0.0), float2(u.radius - min(v.uv.x, u.res.x - v.uv.x), u.radius - v.uv.y));
  float edge = u.radius - length(d);
  return float4(0.0, 0.0, 0.0, u.radius <= 0 ? 1.0 : smoothstep(-0.5, 0.0, edge));
}

fragment float4 iceField(Vertex coord [[stage_in]], constant Uniforms &u [[buffer(1)]]) {
  float2 p = coord.uv;
  float2 v = p - step(u.res * 0.5, p) * u.res;
  // ice needles radiating from the corner
  float ang = atan2(v.y, v.x);
  float lr = log(length(v) + 12.0);
  float nd = vnoise(float2(ang * 34.0, lr * 2.2)) * 0.65 + vnoise(float2(ang * 90.0, lr * 5.0)) * 0.35;
  float needles = pow(1.0 - abs(nd * 2.0 - 1.0), 12.0);
  // feathery dendrites
  float2 wp = p / 26.0 + float2(fbm(p / 64.0), fbm(p / 64.0 + 7.3)) * 2.2;
  float f = fbm(wp);
  float feathers = pow(1.0 - abs(f * 2.0 - 1.0), 11.0);
  float fine = pow(1.0 - abs(vnoise(p / 2.6 + f * 3.0) * 2.0 - 1.0), 16.0);
  return float4(fbm(p / 85.0), needles, feathers, fine);
}

fragment float4 frost(Vertex v [[stage_in]], constant Uniforms &u [[buffer(1)]], texture2d<float> field [[texture(0)]]) {
  constexpr sampler s(filter::linear, address::clamp_to_edge);
  float2 uv = v.uv / u.res;
  float4 ice = field.sample(s, uv);
  float noise = ice.r - 0.5;
  float2 nearest = min(v.uv, u.res - v.uv) / min(u.res.x, u.res.y);
  float r = length(nearest);
  float edge = min(nearest.x, nearest.y);
  float corners = cornerMask(u.amount, r, edge, noise);
  float weather = cornerMask(u.weather, r, edge, noise);
  float2 axis = abs(uv * 2.0 - 1.0);
  float outer = max(axis.x, axis.y);
  float distanceIn = 1.0 - mix(outer, length(axis) * 0.707107, 0.28);
  float front = 1.18 * u.spread - 0.035 - distanceIn - noise * 0.19;
  float cover = smoothstep(-0.07, 0.045, front) * smoothstep(0.0, 0.08, u.spread);

  // 半径用当前屏幕可绘区域的半对角线归一化，保持融化洞为正圆。
  float radial = length(2.0 * v.uv - u.res) / length(u.res);
  float boundary = radial + noise * 0.095 * smoothstep(0.0, 0.12, radial) - u.thaw * 1.065;
  float frozen = u.thaw > 0.0 ? smoothstep(-0.016, 0.016, boundary) : 1.0;
  float rim = u.thaw > 0.0 ? 1.0 - smoothstep(0.0, 0.026, abs(boundary)) : 0.0;
  float mask = max(weather, max(corners, cover) * frozen);
  if (mask <= 0.002) discard_fragment();

  float dense = 1.0 - smoothstep(0.0, 0.32, r);
  float crystals = ice.b * 0.56 + ice.g * (0.1 + dense * 0.34) + ice.a * 0.12;
  float lace = 0.065 + 0.2 * dense * dense + crystals;
  float glass = 0.565 + 0.12 * outer * outer + noise * 0.13 + crystals * (0.11 + 0.32 * outer);
  float a = max(max(corners, weather) * lace, cover * glass);
  a = max(weather * lace, a * frozen);
  float3 col = mix(float3(0.74, 0.86, 0.97), float3(1.0),
                 clamp(crystals + ice.a * 0.4 + ice.r * 0.22 + rim * 0.7, 0.0, 1.0));
  if (u.time >= 0.0) {
    float g = hash12(floor(v.uv / 2.5));
    if (g > 0.994) {
      float glint = pow(max(0.0, sin(u.time * (0.8 + g * 2.0) + g * 40.0)), 16.0) * mask;
      col = mix(col, float3(1.0), glint);
      a += glint * 0.5;
    }
  }
  a = min(a + rim * mask * 0.1, 0.78);
  return float4(col * a, a);
}
