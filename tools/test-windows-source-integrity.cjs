'use strict';
// Black-box preservation guard for the extracted Windows CLI. All originals,
// excluded siblings and libraries are generated in a newly created scratch
// directory. No user library, clipboard, recycle bin or removable drive.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const zlib = require('node:zlib');
const readline = require('node:readline');
const {spawn, spawnSync} = require('node:child_process');

const [exeArg, scratchArg, option] = process.argv.slice(2);
assert.equal(process.platform, 'win32', 'Run against the Windows packaged CLI');
assert.ok(exeArg && path.isAbsolute(exeArg) && path.basename(exeArg).toLowerCase() === 'refshelf.exe', 'Usage: node tools/test-windows-source-integrity.cjs <absolute extracted refshelf.exe> [absolute disposable scratch parent] [--stress]');
assert.ok(option === undefined || option === '--stress', 'Unknown option');
const exe = fs.realpathSync(exeArg);
const scratchParent = fs.realpathSync(scratchArg || os.tmpdir());
assert.ok(fs.statSync(exe).isFile());
assert.ok(fs.statSync(scratchParent).isDirectory());
const area = fs.mkdtempSync(path.join(scratchParent, 'source-integrity-'));
const originals = path.join(area, 'originals');
const importDir = path.join(originals, 'copy input');
const connectedDir = path.join(originals, 'linked folder');
const excludedDir = path.join(originals, 'excluded sibling');
const library = path.join(area, 'library');
const stress = option === '--stress';
const checks = [];
const assets = path.join(__dirname, '../work/assets');
const digest = file => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
function localPath(file) {
  assert.equal(typeof file,'string','Expected a returned file path');
  // The trusted Windows CLI may return an extended drive pathname. Do not
  // accept UNC, device paths or relative paths as synthetic fixture originals.
  const plain=file.startsWith('\\\\?\\')?file.slice(4):file;
  assert.match(plain,/^[A-Za-z]:[\\/]/u,'Expected local absolute drive path');
  return path.resolve(plain);
}
function inside(root,file) {
  const rel=path.relative(root,file);
  return Boolean(rel && !rel.startsWith('..') && !path.isAbsolute(rel));
}
function scopedFile(file,roots) {
  const lexical=localPath(file);
  assert.ok(roots.some(root=>inside(root,lexical)),'Refuse path outside synthetic fixture');
  const resolved=localPath(fs.realpathSync.native(lexical));
  assert.ok(roots.some(root=>inside(localPath(fs.realpathSync.native(root)),resolved)),'Refuse redirected path outside synthetic fixture');
  assert.ok(fs.statSync(resolved).isFile());
  return resolved;
}

function write(file, bytes) {
  fs.mkdirSync(path.dirname(file), {recursive: true});
  fs.writeFileSync(file, bytes, {flag: 'wx'});
  return file;
}
function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) ? 0xedb88320 : 0);
  }
  return (crc ^ 0xffffffff) >>> 0;
}
function chunk(kind, data) {
  const body = Buffer.concat([Buffer.from(kind), data]);
  const length = Buffer.alloc(4), check = Buffer.alloc(4);
  length.writeUInt32BE(data.length); check.writeUInt32BE(crc32(body));
  return Buffer.concat([length, body, check]);
}
function png(folder, index, seed, width = 24, height = 16) {
  const h = Buffer.alloc(13); h.writeUInt32BE(width); h.writeUInt32BE(height,4); h[8] = 8; h[9] = 2;
  const raw = Buffer.alloc(height * (width * 3 + 1));
  let state = seed >>> 0;
  for (let y = 0; y < height; y++) {
    for (let j = 1; j <= width * 3; j++) {
      state ^= state << 13; state ^= state >>> 17; state ^= state << 5;
      raw[y * (width * 3 + 1) + j] = state & 255;
    }
  }
  const file = path.join(folder, 'nested '+(index%3), `image ${index} \u0424\u043e\u0442\u043e \u{1f98a}.png`);
  return write(file, Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',zlib.deflateSync(raw,{level:1})),chunk('IEND',Buffer.alloc(0))]));
}
function inventory() {
  const result = {};
  function visit(dir) {
    for (const entry of fs.readdirSync(dir).sort()) {
      const file = path.join(dir, entry), stat = fs.lstatSync(file,{bigint:true});
      assert.ok(stat.isDirectory() || stat.isFile(), `No aliases in synthetic fixture: ${entry}`);
      const key = path.relative(originals,file).split(path.sep).join('/');
      result[key] = {kind:stat.isDirectory()?'directory':'file', size:stat.isFile()?String(stat.size):null,
        sha256:stat.isFile()?digest(file):null, birthtimeNs:String(stat.birthtimeNs), mtimeNs:String(stat.mtimeNs), inode:String(stat.ino)};
      if (stat.isDirectory()) visit(file);
    }
  }
  visit(originals);
  return result;
}
function unchanged(label, initial) {
  const now=inventory();
  // Deliberately omit access time: the independent SHA inventory itself reads files.
  assert.deepEqual(now,initial,`Source or excluded sibling changed after ${label}`);
  checks.push(label);
}
function command(args, options={}) {
  const result = spawnSync(exe,args,{cwd:area,windowsHide:true,timeout:30000,maxBuffer:4*1024*1024,...options});
  if(result.error) throw result.error;
  assert.equal(result.status,0,`${args[0]} failed: ${String(result.stderr).slice(0,2000)}`);
  return result.stdout;
}
const cli = (...args) => JSON.parse(command([...args,'--json'],{encoding:'utf8'}));

class Session {
  constructor(root) {
    this.proc=spawn(exe,['serve',root],{cwd:area,windowsHide:true,stdio:['pipe','pipe','pipe']});
    this.stderr=''; this.proc.stderr.on('data',bytes=>{this.stderr+=bytes.toString();});
    this.lines=readline.createInterface({input:this.proc.stdout})[Symbol.asyncIterator]();
    this.exit=new Promise((resolve,reject)=>{this.proc.once('error',reject);this.proc.once('exit',(code,signal)=>resolve({code,signal}));});
    this.id=0;
    // Kill only our own subprocess if a framed request hangs. No process group
    // or global clipboard/session manipulation in this deterministic CI guard.
    this.timeout=setTimeout(()=>this.proc.kill(),stress?180000:60000);
    this.timeout.unref();
  }
  async call(method, params={}) {
    const id=String(++this.id);
    this.proc.stdin.write(JSON.stringify({id,method,params})+'\n');
    for (;;) {
      const {done,value}=await this.lines.next();
      assert.ok(!done,`CLI stopped replying to ${method}: ${this.stderr.slice(0,500)}`);
      const frame=JSON.parse(value);
      if(frame.event) continue;
      assert.equal(frame.id,id);
      assert.ok(!frame.error,`${method}: ${JSON.stringify(frame.error)}`);
      return frame.result;
    }
  }
  async all() {
    let page={limit:100},all=[];
    do {const result=await this.call('catalog.search',{page});all.push(...result.items);page=result.next_page;} while(page);
    return all;
  }
  async close() {
    this.proc.stdin.end();
    const {code}=await this.exit;
    clearTimeout(this.timeout);
    assert.equal(code,0,this.stderr);
  }
  abort() { clearTimeout(this.timeout); if (this.proc.exitCode === null) this.proc.kill(); }
}
function importPaths(session, files) {
  return session.call('item.import',{sources:files.map(file=>({path:file})),video_validation:'quick',progress:true});
}
function copyCheck(report) {
  for (const item of [...report.added,...report.promoted,...report.duplicate]) {
    const dest=scopedFile(path.resolve(library,item.own_path),[path.join(library,'media')]);
    const source=scopedFile(item.source,[originals]);
    assert.equal(digest(dest),digest(source),'Imported copy differs from original');
  }
}
function thumb(file) {
  const bytes=command(['exchange-native','thumbnail'],{input:JSON.stringify({path:file,size:128})});
  assert.ok(bytes.length>=33 && bytes.length<=1153433);
  assert.equal(bytes.subarray(0,8).toString('hex'),'89504e470d0a1a0a');
  assert.ok(bytes.readUInt32BE(16)>0 && bytes.readUInt32BE(16)<=128);
  assert.ok(bytes.readUInt32BE(20)>0 && bytes.readUInt32BE(20)<=128);
}
async function previewCards(session,cards) {
  let thumbnails=0,videos=0;
  for(const card of cards) {
    const preview=await session.call('item.preview',{id:card.id});
    // Preview only a path returned by this disposable catalog, not any user path.
    const file=scopedFile(preview.path,[importDir, connectedDir, path.join(library,'media')]);
    if(preview.media_type==='video') {assert.ok(fs.readFileSync(file).length>0);videos++;}
    else {thumb(file);thumbnails++;}
  }
  return {thumbnails,videos};
}
async function run() {
  const importFiles=[], linkedFiles=[];
  const copyCount=stress?64:4, linkCount=stress?96:5;
  for(let i=0;i<copyCount;i++) importFiles.push(png(importDir,i,1000+i,stress?512:24,stress?384:16));
  for(let i=0;i<linkCount;i++) linkedFiles.push(png(connectedDir,i,2000+i,stress?512:32,stress?384:20));
  const duplicate=write(path.join(importDir,'duplicate.png'),fs.readFileSync(importFiles[0]));
  const badImport=write(path.join(importDir,'corrupt.jpg'),Buffer.from('deliberately malformed JPEG'));
  const badLink=write(path.join(connectedDir,'corrupt.png'),Buffer.from('deliberately malformed PNG'));
  const wrongExtension=write(path.join(importDir,'wrong extension.jpg'),fs.readFileSync(importFiles[1]));
  const linkedGif=write(path.join(connectedDir,'animated.gif'),fs.readFileSync(path.join(assets,'orbit.gif')));
  const linkedVideo=write(path.join(connectedDir,'video.mp4'),fs.readFileSync(path.join(assets,'flower.mp4')));
  for(const folder of [importDir,connectedDir,excludedDir]) {
    write(path.join(folder,'not media.txt'),Buffer.from('synthetic sentinel: keep exact bytes'));
    write(path.join(folder,'nested sibling','excluded.dat'),Buffer.from([0,1,2,3,255]));
  }
  const outside=png(excludedDir,0,9999);
  const initial=inventory();
  const initialFiles=Object.values(initial).filter(v=>v.kind==='file').length;
  fs.writeFileSync(path.join(area,'inventory-before.json'),JSON.stringify(initial,null,2));
  let session;
  try {
    assert.equal(cli('library','init',library).api_version,1);
    session=new Session(library);
    assert.equal((await session.call('protocol.info')).version,1);
    const imported=await importPaths(session,[...importFiles,duplicate,wrongExtension,badImport]);
    assert.equal(imported.added.length,copyCount);assert.ok(imported.duplicate.length>=1);assert.ok(imported.failed.some(f=>scopedFile(f.source,[importDir])===scopedFile(badImport,[importDir])));
    copyCheck(imported);unchanged('import and malformed input',initial);
    const repeated=await importPaths(session,importFiles);
    assert.equal(repeated.added.length,0);assert.equal(repeated.duplicate.length,copyCount);assert.equal(repeated.failed.length,0);
    copyCheck(repeated);unchanged('duplicate import',initial);
    const source=await session.call('source.add',{path:connectedDir});
    const scan=await session.call('source.scan',{id:source.id,progress:true});
    assert.equal(scan.added,linkCount+2);assert.ok(scan.failures.length>=1);unchanged('connected folder scan',initial);
    const cards=(await session.all()).filter(c=>c.state==='available');
    assert.equal(cards.length,copyCount+linkCount+2);
    assert.equal(cards.filter(c=>c.external_path && !c.own_path).length,linkCount+2);
    const linked=cards.filter(c=>c.external_path&&!c.own_path);
    const id=linked[0].id,tag=await session.call('tag.create',{name:'integrity fixture'});
    await session.call('item.assign',{ids:[id],patch:{add_tags:[tag.id]}});
    await session.call('item.edit',{id,note:'synthetic note',favorite:true});
    const meta=await session.call('item.info',{id});assert.ok(meta.tags.includes(tag.id)&&meta.favorite&&meta.note==='synthetic note');
    unchanged('external file metadata',initial);
    let previewStats;
    if(stress) {
      // A separate read session loads frames while the primary session rescans.
      const reader=new Session(library);
      try {
        [previewStats]=await Promise.all([previewCards(reader,cards),session.call('source.scan',{id:source.id,progress:true})]);
        await reader.close();
      } catch(e) {reader.abort();throw e;}
    } else previewStats=await previewCards(session,cards);
    assert.equal(previewStats.thumbnails,copyCount+linkCount+1);assert.equal(previewStats.videos,1);
    const lease=await session.call('exchange.resolve',{ids:[id]});assert.equal(lease.files.length,1);assert.equal(lease.failed.length,0);assert.ok(scopedFile(lease.files[0].path,[connectedDir]));assert.ok((await session.call('exchange.release',{lease:lease.lease})).released);
    unchanged('preview/thumbnail and verified export lease',initial);
    const rescan=await session.call('source.scan',{id:source.id,progress:true});assert.equal(rescan.added,0);unchanged('rescan',initial);
    await session.call('source.remove',{id:source.id});unchanged('disconnect',initial);
    assert.ok(fs.existsSync(outside)&&fs.existsSync(badLink)&&fs.existsSync(linkedGif)&&fs.existsSync(linkedVideo));
    copyCheck(imported);
    await session.close();session=null;
    assert.equal(cli('library','check',library).integrity,'ok');
    unchanged('final library integrity check',initial);
    console.log(JSON.stringify({result:'source_integrity_ok',files:initialFiles,checks,previewStats,stress,fixture:area}));
  } finally {
    if(session) session.abort();
    const final=inventory();fs.writeFileSync(path.join(area,'inventory-after.json'),JSON.stringify(final,null,2));
    // Report mutation even if another assertion failed. Keep the synthetic
    // fixture and inventories available for inspection; no automatic deletion.
    assert.deepEqual(final,initial,'Final source inventory differs');
  }
}
run().catch(error=>{console.error(error);console.error(`Retained synthetic fixture: ${area}`);process.exitCode=1;});