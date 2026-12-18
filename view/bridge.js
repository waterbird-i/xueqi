// 页面只与创建它的本地窗口通信。面板和桌面分别由 Rust 验证消息类型及来源。
export function post(message) {
  const timed = message.kind === 'ack' || message.kind === 'painted';
  const start = timed ? performance.now() : 0;
  let payload = JSON.stringify(message);
  // 序列化主体之后再附测量值，避免对截图等大回执执行两遍 JSON.stringify。
  if (timed) payload = payload.slice(0, -1) + ',"replySerializeMs":' + (performance.now() - start) + '}';
  if (window.webkit?.messageHandlers?.xueqi) {
    window.webkit.messageHandlers.xueqi.postMessage(payload);
  } else {
    window.chrome.webview.postMessage(payload);
  }
}

export function receive(fn) {
  window.xqPacket = data => {
    try {
      const t = performance.now();
      const parsed = typeof data === 'string' ? JSON.parse(data) : data;
      fn(parsed, performance.now() - t);
    } catch (error) {
      post({ kind: 'error', message: String(error), stack: error.stack });
    }
  };
  window.chrome?.webview?.addEventListener('message', e => window.xqPacket(e.data));
}
window.addEventListener('error', e => post({ kind: 'error', message: e.message, line: e.lineno }));
window.addEventListener('unhandledrejection', e => post({ kind: 'error', message: String(e.reason) }));
