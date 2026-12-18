// 只在本地验收运行，覆盖与生产面板共享的真实文本函数。
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { words, formatCountdown, formatInterval, formatResumeTime, restoreMessage, weatherStatus } from '../view/labels.mjs';

test('标签源与冻结摘要相同，不依赖旧仓目录', () => {
  const contents = readFileSync(new URL('../view/labels.mjs', import.meta.url));
  const list = readFileSync(new URL('./frozen.sha256', import.meta.url), 'utf8');
  const expected = list.split('\n').find(s => s.endsWith('  src/panel/labels.mjs')).split(' ')[0];
  assert.equal(createHash('sha256').update(contents).digest('hex'), expected);
});

test('雪量、积雪与风力在每条分界线切换', () => {
  const all = [
    ['snowfall', [0.02, 0.25, 0.5, 0.75], ['无雪', '零星小雪', '中雪', '大雪', '暴雪']],
    ['accumulation', [0.25, 0.6, 0.85], ['缓慢', '自然', '快速', '飞速']],
    ['wind', [0.1, 0.4, 0.7], ['无风', '微风', '阵风', '狂风']],
  ];
  for (const [field, thresholds, text] of all) {
    const format = words[field];
    assert.equal(format(0), text[0]);
    assert.equal(format(1), text.at(-1));
    for (const [i, boundary] of thresholds.entries()) {
      assert.equal(format(boundary - 0.00001), text[i]);
      assert.equal(format(boundary), text[i+1]);
    }
  }
});

test('整分钟、小数秒、跨整点与七档清雪间隔', () => {
  assert.deepEqual([15, 30, 45, 60, 90, 120, 180].map(formatInterval),
    ['15 分钟', '30 分钟', '45 分钟', '1 小时', '1 小时 30 分钟', '2 小时', '3 小时']);
  const cases = [[-1,'—'], [0,'—'], [1,'0 分 0 秒'], [999,'0 分 0 秒'], [1000,'0 分 1 秒'],
    [59999,'0 分 59 秒'], [60000,'1 分 0 秒'], [3599999,'59 分 59 秒'],
    [3600000,'1 时 0 分'], [5400000,'1 时 30 分'], [86400000,'24 时 0 分']];
  for (const [time, value] of cases) assert.equal(formatCountdown(time), value);
});

test('跨月、跨年、过午夜和明早八点用本地日历显示', () => {
  const now = new Date(2026, 11, 31, 23, 45);
  const today = new Date(2026, 11, 31, 23, 59);
  const next = new Date(2027, 0, 1, 0, 0);
  const eight = new Date(2027, 0, 1, 8, 0);
  assert.equal(formatResumeTime(today.getTime(), now), '暂停至今天 23:59');
  assert.equal(formatResumeTime(next.getTime(), now), '暂停至明天 00:00');
  assert.equal(formatResumeTime(eight.getTime(), now), '暂停至明天 08:00');
  assert.equal(formatResumeTime(eight.getTime(), next), '暂停至今天 08:00');
});

test('天气严格大于临界值，显示雪深以厘米保留一位小数', () => {
  const cases = [[0,'此刻无雪'], [1,'零星小雪'], [120,'零星小雪'], [121,'小雪轻飘'],
    [700,'小雪轻飘'], [701,'大雪纷飞'], [1800,'大雪纷飞'], [1801,'暴风雪']];
  for (const [amount, text] of cases) {
    assert.equal(weatherStatus(amount, .2), text);
    assert.equal(weatherStatus(amount, .201), text + ' · 积雪 0.2 厘米');
    assert.equal(weatherStatus(amount, 12.39), text + ' · 积雪 12.4 厘米');
  }
});

test('批量恢复仅展示首个错误，保留总失败数量', () => {
  assert.equal(restoreMessage([{ok:true}]), '已还原所有文件夹图标');
  assert.equal(restoreMessage([{ok:true}, {ok:false,error:'已移动'}, {ok:false,error:'无权限'}]),
    '有 2 项未能还原：已移动');
});

test('离线目录不会显示全部还原，提示移回原处或重新连接', () => {
  const error = '找不到文件夹，请移回原处或重新连接磁盘后重试。';
  const message = restoreMessage([{ ok: false, error }, { ok: true }]);
  assert.equal(message, '有 1 项未能还原：' + error);
  assert.doesNotMatch(message, /已还原所有/);
});
