import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';

// WebView 接收一份内联 HTML，不能依赖外部模块或开发服务器。
await build({
  absWorkingDir: fileURLToPath(new URL('.', import.meta.url)),
  entryPoints: ['src/main.tsx'],
  outfile: '../../target/dodo-ui/progress.js',
  bundle: true,
  platform: 'browser',
  format: 'iife',
  globalName: 'xqProgress',
  target: ['safari16', 'chrome105'],
  minify: true,
  legalComments: 'inline',
  define: { 'process.env.NODE_ENV': '"production"' },
});
