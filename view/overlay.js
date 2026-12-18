import { post, receive } from './bridge.js';
import { Renderer } from './renderer.js';
import { loadTextures, originalCanvas } from './dodoArt.js';

// 仅受限试跑入口可请求，按画笔实际使用的裁剪与描边输出逐帧对照页。
function contactSheet([name, count]) {
  const sheet = document.createElement('canvas');
  sheet.width = 204 * 6;
  sheet.height = 204 * Math.ceil(count / 6);
  const ctx = sheet.getContext('2d');
  for (let index = 0; index < count; index++) {
    ctx.drawImage(originalCanvas({ name, index }), (index % 6) * 204, Math.floor(index / 6) * 204);
  }
  return sheet.toDataURL('image/png');
}

// 没有游戏时钟或输入逻辑。提交序号与实际光栅覆盖范围一起回传，供原生层核验。
async function start() {
  const canvas = document.querySelector('canvas');
  canvas.addEventListener('webglcontextlost', e => {
    e.preventDefault();
    post({ kind: 'lost' });
  });
  const renderer = new Renderer(canvas);
  await loadTextures(window.xqTextures);
  function submit(frame, parseMs) {
    const start = performance.now();
    renderer.resize(frame.w, frame.h, frame.dpr);
    const ink = renderer.render(frame);
    const submitted = performance.now();
    const capture = frame.contact ? contactSheet(frame.contact)
      : frame.capture ? canvas.toDataURL('image/png') : undefined;
    const ack = { kind: 'ack', epoch: frame.epoch, seq: frame.seq, ink, parseMs,
      submitted, submittedWallMs: performance.timeOrigin + submitted,
      drawMs: submitted - start, decodeMs: renderer.decodeMs, draws: renderer.draws,
      width: canvas.width, height: canvas.height, capture };
    if (frame.delayAck) setTimeout(() => post(ack), frame.delayAck);
    else post(ack);
  }
  receive((frame, parseMs) => {
    if (frame.drawDelay) setTimeout(() => submit(frame, parseMs), frame.drawDelay);
    else submit(frame, parseMs);
  });
  post({ kind: 'ready', dpr: window.devicePixelRatio,
    width: window.innerWidth, height: window.innerHeight });
}
start();
