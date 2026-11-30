const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { createPreviewServer } = require('../work/serve.cjs');
const root = path.resolve(__dirname, '..');
function run(file, env = process.env) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [file], { cwd: root, env, stdio: 'inherit' });
    child.once('error', reject);
    child.once('exit', code => code === 0 ? resolve() : reject(new Error(file + ' exited with ' + code)));
  });
}
(async () => {
  await run('work/build.cjs');
  await run('tools/check-project.cjs');
  const server = createPreviewServer();
  try {
    await new Promise((resolve, reject) => { server.once('error', reject); server.listen(0, '127.0.0.1', resolve); });
    const url = 'http://127.0.0.1:' + server.address().port;
    const response = await fetch(url);
    assert.equal(response.status, 200);
    assert.ok(Buffer.from(await response.arrayBuffer()).equals(fs.readFileSync(path.join(root, 'outputs/index.html'))));
    const env = { ...process.env, REFSHELF_TEST_URL: url };
    for (const file of ['check.cjs', 'check-enhancements.cjs', 'check-collections-v3.cjs', 'check-grid-v2.cjs', 'check-import-tab.cjs']) await run('work/' + file, env);
    console.log('PASS: full prototype verification');
  } finally {
    await new Promise(resolve => server.close(resolve));
  }
})().catch(error => { console.error(error.message); process.exitCode = 1; });
