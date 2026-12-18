// 面板和读屏提示共用同一组中文刻度。
export const words = {
  snowfall: (v) => (v < 0.02 ? '无雪' : v < 0.25 ? '零星小雪' : v < 0.5 ? '中雪' : v < 0.75 ? '大雪' : '暴雪'),
  accumulation: (v) => (v < 0.25 ? '缓慢' : v < 0.6 ? '自然' : v < 0.85 ? '快速' : '飞速'),
  wind: (v) => (v < 0.1 ? '无风' : v < 0.4 ? '微风' : v < 0.7 ? '阵风' : '狂风'),
};

export function formatInterval(minutes) {
  if (minutes < 60) return `${minutes} 分钟`;
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60)} 小时` + (rest ? ` ${rest} 分钟` : '');
}

export function formatCountdown(ms) {
  if (ms <= 0) return '—';
  const minutes = Math.floor(ms / 60000);
  if (minutes >= 60) return `${Math.floor(minutes / 60)} 时 ${minutes % 60} 分`;
  return `${minutes} 分 ${Math.floor(ms / 1000) % 60} 秒`;
}

export function formatResumeTime(timestamp, now = new Date()) {
  const until = new Date(timestamp);
  const time = until.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });
  return `暂停至${until.toDateString() === now.toDateString() ? '今天' : '明天'} ${time}`;
}

export function restoreMessage(results) {
  const failed = results.filter((r) => !r.ok);
  return failed.length ? `有 ${failed.length} 项未能还原：${failed[0].error}` : '已还原所有文件夹图标';
}

export function weatherStatus(flakes, depth) {
  const mood = flakes > 1800 ? '暴风雪' : flakes > 700 ? '大雪纷飞' : flakes > 120 ? '小雪轻飘' : flakes > 0 ? '零星小雪' : '此刻无雪';
  return depth > 0.2 ? `${mood} · 积雪 ${depth.toFixed(1)} 厘米` : mood;
}
