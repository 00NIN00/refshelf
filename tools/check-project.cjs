const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const spec = read('SPEC.md');
for (const [prefix, pattern] of [['R', /^R-(\d+)\./gm], ['A', /^\| A-(\d+) \|/gm], ['O', /^\| O-(\d+) \|/gm]]) {
  const ids = [...spec.matchAll(pattern)].map(match => Number(match[1]));
  assert.ok(ids.length, 'Missing ' + prefix + ' identifiers');
  assert.deepEqual(ids, Array.from({ length: ids.length }, (_, i) => i + 1), prefix + ' identifier order');
}
const script = read('work/prototype.html').match(/<script>([\s\S]+)<\/script>/);
assert.ok(script, 'Prototype script missing');
new vm.Script(script[1]);
const credits = JSON.parse(read('work/credits.json'));
const media = fs.readdirSync(path.join(root, 'work/assets')).filter(file => /\.(jpg|gif|mp4)$/.test(file)).sort();
const attributed = credits.flatMap(credit => {
  assert.ok(credit.author && !credit.author.includes('Автор указан'), 'Missing named media author');
  assert.ok(credit.license && credit.files?.length, 'Missing media license/files');
  assert.ok(credit.url || credit.license === 'MIT', 'Missing original media source');
  return credit.files;
}).sort();
assert.equal(media.length, 18);
assert.equal(new Set(attributed).size, attributed.length);
assert.deepEqual(attributed, media, 'Every demo file needs exactly one attribution');
const notices = read('THIRD_PARTY_NOTICES.md');
for (const file of media) assert.ok(notices.includes(file), 'Notice missing for ' + file);
let candidates;
if (fs.existsSync(path.join(root, '.git'))) {
  const result = spawnSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z'], { cwd: root, encoding: 'utf8' });
  assert.equal(result.status, 0, 'Cannot inspect Git publication candidates');
  candidates = [...new Set(result.stdout.split('\0').filter(Boolean))];
} else {
  const walk = directory => fs.readdirSync(path.join(root, directory), { withFileTypes: true }).flatMap(entry => {
    const file = path.posix.join(directory, entry.name);
    if (['node_modules', '.git', '.local', 'dist', 'target'].includes(entry.name)) return [];
    return entry.isDirectory() ? walk(file) : [file];
  });
  candidates = walk('');
}
let links = 0;
const sensitivePatterns = [
  ['private key', /-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/],
  ['GitHub token', /\b(?:ghp_|github_pat_)[A-Za-z0-9_]{24,}\b/],
  ['AWS access key', /\bAKIA[0-9A-Z]{16}\b/],
  ['local personal path', /C:[\\/]+(?:Users[\\/]+NIN\b|ME[\\/]+AI[\\/]+LibraryMediaFiles\b)/i],
];
for (const file of candidates) {
  assert.ok(!/^(?:node_modules|\.local|target|dist)\/|(?:^|\/)\.env(?:\.|$)|\.(?:sqlite|db)(?:-|$)/.test(file), 'Private/generated file selected: ' + file);
  if (!/\.(?:md|cjs|json|ya?ml|toml|py|html|txt|rs|sql|lock|cs|ps1)$/.test(file)) continue;
  const text = read(file);
  for (const [label, pattern] of sensitivePatterns) assert.ok(!pattern.test(text), label + ' found in ' + file);
  if (file.endsWith('.md')) {
    assert.equal((text.match(/^```/gm) || []).length % 2, 0, 'Unclosed code fence: ' + file);
    for (const match of text.matchAll(/\[[^\]\n]+\]\(([^)]+)\)/g)) {
      const href = match[1];
      if (/^[a-z]+:/i.test(href) || href.startsWith('#')) continue;
      const target = decodeURIComponent(href.split('#')[0]);
      assert.ok(fs.existsSync(path.resolve(root, path.dirname(file), target)), 'Broken link in ' + file + ': ' + target);
      links++;
    }
  }
  if (/\.ya?ml$/.test(file) && file.startsWith('.github/workflows/')) {
    for (const match of text.matchAll(/uses:\s*([^\s#]+)/g)) assert.match(match[1], /^[\w.-]+\/[\w.-]+@[a-f0-9]{40}$/, 'Pin action to an upstream commit');
    assert.ok(!text.includes('pull_request_target:'), 'Do not run fork code with target-repository privileges');
  }
}
console.log('PASS: specification, script syntax, 18 media attributions, ' + links + ' local links and publication candidates');
