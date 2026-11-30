const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const root = path.resolve(__dirname, '..');
for (const file of ['work/build.cjs', 'tools/check-project.cjs']) {
  const result = spawnSync(process.execPath, [file], { cwd: root, stdio: 'inherit' });
  assert.equal(result.status, 0, file + ' failed');
}
const directory = path.join(root, 'dist/refshelf-prototype');
fs.mkdirSync(directory, { recursive: true });
fs.copyFileSync(path.join(root, 'outputs/index.html'), path.join(directory, 'index.html'));
fs.copyFileSync(path.join(root, 'LICENSE'), path.join(directory, 'LICENSE'));
const notices = fs.readFileSync(path.join(root, 'THIRD_PARTY_NOTICES.md'), 'utf8').replaceAll('](work/assets/', '](https://github.com/00NIN00/refshelf/blob/main/work/assets/');
fs.writeFileSync(path.join(directory, 'THIRD_PARTY_NOTICES.md'), notices);
fs.writeFileSync(path.join(directory, 'README.txt'), 'RefShelf — interface prototype, not a desktop release.\nOpen index.html in Edge or Chrome. No server or network is needed.\nImported media is temporary and disappears after reloading.\nProject code: MIT; demo media: separate licenses in THIRD_PARTY_NOTICES.md.\nhttps://github.com/00NIN00/refshelf\n');
const output = ['index.html', 'LICENSE', 'THIRD_PARTY_NOTICES.md', 'README.txt'];
const checksums = output.map(file => crypto.createHash('sha256').update(fs.readFileSync(path.join(directory, file))).digest('hex') + '  ' + file);
fs.writeFileSync(path.join(directory, 'SHA256SUMS.txt'), checksums.join('\n') + '\n');
assert.ok(fs.readFileSync(path.join(directory, 'index.html')).equals(fs.readFileSync(path.join(root, 'outputs/index.html'))));
console.log('Prototype bundle: dist/refshelf-prototype (not a Windows application)');
