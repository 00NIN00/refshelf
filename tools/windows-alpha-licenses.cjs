// Build-time only: copy notices from the exact declared runtime inputs; no downloads.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const [stage, cargo, platform = 'x86_64-pc-windows-msvc'] = process.argv.slice(2);
if (!['x86_64-pc-windows-msvc','x86_64-unknown-linux-gnu'].includes(platform)) throw Error('Unsupported runtime notice target');
if (!stage || !cargo) throw Error('Usage: node tools/windows-alpha-licenses.cjs <fresh portable stage> <cargo.exe>');
const root = path.resolve(__dirname, '..');
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const out = path.join(stage, 'licenses');
fs.mkdirSync(out); // no reuse or overwrite
const known = new Set([
  'MIT', 'MIT OR Apache-2.0', 'Apache-2.0 OR MIT', 'MIT/Apache-2.0',
  'Unlicense OR MIT', '(MIT OR Apache-2.0) AND Unicode-3.0', 'Zlib OR Apache-2.0 OR MIT', 'Zlib',
]);
if (platform==='x86_64-unknown-linux-gnu') for (const expression of [
  '0BSD OR MIT OR Apache-2.0', 'Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT',
  'BSD-3-Clause OR Apache-2.0', 'MIT OR Apache-2.0 OR Zlib', 'MIT OR Zlib OR Apache-2.0',
]) known.add(expression);
const noticePattern = /^(?:licen[cs]e|copying|copyright|notice)(?:$|[-_.])/i;
const inventory = [];
function checkFile(file) {
  const stat = fs.lstatSync(file);
  if (!stat.isFile() || stat.size === 0 || stat.size > 2 * 1024 * 1024)
    throw Error('Invalid local notice: '+path.basename(file));
}
function ownFiles(directory, explicit) {
  const files = fs.readdirSync(directory).filter(name => noticePattern.test(name));
  if (explicit) {
    // All presently reviewed packages use source-root notices.
    if (path.basename(explicit) !== explicit) throw Error('New explicit license path requires review');
    files.push(explicit);
  }
  return [...new Set(files)].sort();
}
function record(kind, name, version, license, dir, names) {
  if (!/^[\w.-]+$/.test(name) || !/^[0-9][\w.+-]*$/.test(version) || !known.has(license))
    throw Error('Unreviewed '+kind+' dependency/license: '+name+'@'+version+' '+license);
  if (!names.length || !names.some(n=>/^(?:licen[cs]e|copying)/i.test(n)))
    throw Error('No supplied license for '+name+'@'+version);
  const target = kind+'-'+name+'-'+version;
  fs.mkdirSync(path.join(out,target));
  const files=[];
  for(const name of names) {
    if (!/^[\w.-]+$/.test(name)) throw Error('Unexpected license filename: '+name);
    const input=path.join(dir,name);
    checkFile(input);
    fs.copyFileSync(input,path.join(out,target,name),fs.constants.COPYFILE_EXCL);
    files.push('licenses/'+target+'/'+name);
  }
  inventory.push({kind,name,version,license,files});
}
const desktop = path.join(root,'apps','desktop');
const bundledJs = ['react','react-dom','scheduler'];
const lock = read(path.join(desktop,'package-lock.json'));
for (const name of bundledJs) {
  const dir=path.join(desktop,'node_modules',name);
  const installed=read(path.join(dir,'package.json'));
  const pin=lock.packages?.['node_modules/'+name];
  if (!pin?.integrity || pin.version!==installed.version || installed.name!==name)
    throw Error('Missing/mismatched npm lock input: '+name);
  for(const dep of Object.keys(installed.dependencies ?? {}))
    if(!bundledJs.includes(dep)) throw Error('New renderer dependency requires inventory review: '+dep);
  record('npm',name,installed.version,installed.license,dir,ownFiles(dir));
}

const graph=JSON.parse(execFileSync(cargo,
  ['metadata','--locked','--offline','--format-version','1','--filter-platform',platform],
  {cwd:root,encoding:'utf8',windowsHide:true,maxBuffer:16*1024*1024}));
const packages=new Map(graph.packages.map(p=>[p.id,p]));
const nodes=new Map(graph.resolve.nodes.map(n=>[n.id,n]));
const cli=graph.packages.find(p=>graph.workspace_members.includes(p.id)&&p.name==='refshelf');
if(!cli)throw Error('Missing workspace CLI package');
const seen=new Set(), rust=[];
function visit(id){
  if(seen.has(id))return;seen.add(id);
  const p=packages.get(id), node=nodes.get(id);
  if (!p || !node) throw Error('Incomplete Rust resolution');
  if(!graph.workspace_members.includes(id)) {
    if(p.source!=='registry+https://github.com/rust-lang/crates.io-index')
      throw Error('Unreviewed Rust package source: '+p.name);
    rust.push(p);
  }
  // Proc macro and Rust-only dependencies from this closure are documented conservatively.
  // Build/dev-only tools are excluded. Bundled C library is recorded separately below.
  for(const dep of node.deps.filter(d=>d.dep_kinds.some(k=>k.kind===null))) visit(dep.pkg);
}
visit(cli.id);
rust.sort((a,b)=>(a.name+'@'+a.version).localeCompare(b.name+'@'+b.version,'en'));
for(const p of rust) {
  const dir=path.dirname(p.manifest_path);
  record('rust',p.name,p.version,p.license,dir,ownFiles(dir,p.license_file));
}
const sqlite=rust.find(p=>p.name==='libsqlite3-sys');
if (!sqlite) throw Error('Bundled SQLite wrapper is missing');
const sqliteNode=nodes.get(sqlite.id);
if(!sqliteNode.features.includes('bundled'))throw Error('SQLite feature set changed; review native notices');
const sqliteDir=path.join(path.dirname(sqlite.manifest_path),'sqlite3');
const sqliteHeader=fs.readFileSync(path.join(sqliteDir,'sqlite3.h'),'utf8');
const version=sqliteHeader.match(/^#define SQLITE_VERSION\s+"(\d+\.\d+\.\d+)"/m)?.[1];
const opening=sqliteHeader.split(/\r?\n/,10);
const blessing=opening[0]==='/*'&&opening.join('\n').includes('The author disclaims copyright to this source code.')&&opening.join('\n').includes('never taking more than you give.') ? opening.slice(0,9).join('\n')+'\n*/' : null;
if(!version || !blessing) throw Error('No verifiable upstream SQLite version/public-domain notice in the installed bundle');
fs.writeFileSync(path.join(out,'SQLite-PUBLIC-DOMAIN.txt'),
  'SQLite '+version+' bundled via libsqlite3-sys '+sqlite.version+'.\n'+blessing+'\n',{flag:'wx'});
inventory.push({kind:'bundled-native',name:'SQLite',version,license:'Public domain',files:['licenses/SQLite-PUBLIC-DOMAIN.txt']});
for(const f of ['LICENSE','LICENSES.chromium.html','REFSHELF-LICENSE.txt']) {
  // Electron's own HTML notice may be larger than the per-dependency copy bound.
  const info=fs.lstatSync(path.join(stage,f));
  if(!info.isFile()||!info.size)throw Error('Missing runtime notice: '+f);
}
const electron = read(path.join(stage,'BUILD-INFO.json')).electron;
if(!electron||lock.packages?.['node_modules/electron']?.version!==electron)throw Error('Unknown Electron runtime notice scope');
inventory.unshift({kind:'runtime',name:'Electron and its bundled Chromium components',version:electron,
  license:'See upstream Electron and Chromium notices',files:['LICENSE','LICENSES.chromium.html']});
fs.writeFileSync(path.join(stage,'RUNTIME-NOTICES.json'),JSON.stringify(inventory,null,2)+'\n',{flag:'wx'});
console.log('Verified local runtime notice inventory: '+inventory.length+' components');
