// 头、双耳和腿根共用头部变换。根点深埋在下颌内，弯腰时仍有足够的交叠。
export function local(p, x, y) {
  const dx = x * (1 + p.squish * 0.48),
    dy = y * (1 - p.squish);
  const c = Math.cos(p.tilt),
    s = Math.sin(p.tilt);
  return { x: p.x + dx * c - dy * s, y: p.y - 96 + dx * s + dy * c };
}
export function shoe(f, x, y) {
  const dx = f.side * (x > 10 ? 10 + (x - 10) * f.width : x),
    c = Math.cos(f.angle),
    s = Math.sin(f.angle);
  return { x: f.x + dx * c - y * s, y: f.y + dx * s + y * c };
}
