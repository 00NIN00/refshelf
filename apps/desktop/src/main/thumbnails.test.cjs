'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const {Thumbnails,ThumbnailWorkerPool,validPng}=require('./thumbnails.cjs');

const pause=()=>new Promise(resolve=>setImmediate(resolve));
async function until(fn){for(let i=0;i<80;i++){if(fn())return;await pause();}assert.fail('Thumbnail fixture did not settle');}
function png(width=8,height=4,length=64){
 const b=Buffer.alloc(length);
 Buffer.from('89504e470d0a1a0a','hex').copy(b);
 b.writeUInt32BE(13,8);b.write('IHDR',12);b.writeUInt32BE(width,16);b.writeUInt32BE(height,20);
 return b;
}
const token=(grant)=>new URL(grant.url).pathname.split('/').at(-1);
function fixture(options={}){
 let client={};const versions=new Map(),reads=[],decodes=[];
 const thumbs=new Thumbnails({
  current:c=>c===client,
  read:async({id})=>{
   const version=versions.get(id)??0;reads.push(id);
   return {path:'fixture/'+id,version:String(version),unchanged:async()=>version===(versions.get(id)??0)};
  },
  decode:async(file,size,signal)=>{decodes.push(file);return options.decode?options.decode(file,size,signal):png();},
  ...options.limits,
 });
 return {thumbs,reads,decodes,versions,reset:()=>{client={};thumbs.reset();},
  grant:(id,size=128)=>token(thumbs.grant(client,{id,size})),get:(t,signal)=>thumbs.get(t,signal)};
}
test('only bounded PNGs qualify; invalid size grants and paths cannot bypass main',()=>{
 assert.equal(validPng(png(128,1),128),true);
 assert.equal(validPng(png(129,1),128),false);
 assert.equal(validPng(png(1,0),128),false);
 assert.equal(validPng(Buffer.from('<html>'),128),false);
 const f=fixture();
 assert.throws(()=>f.grant('entry',127),/thumbnail/i);
 assert.throws(()=>f.thumbs.grant({}, {id:'x',size:128,path:'untrusted'}),/thumbnail/i);
});
test('thumbnail requests coalesce and persist across metadata-only invalidation, not source change',async()=>{
 const f=fixture(),t=f.grant('item');
 const [a,b]=await Promise.all([f.get(t),f.get(t)]);
 assert.equal(a,b);assert.equal(f.reads.length,1);assert.equal(f.decodes.length,1);
 f.thumbs.invalidate();
 assert.equal(await f.get(t),null);
 assert.ok(await f.get(f.grant('item')));
 assert.equal(f.decodes.length,1,'file identity unchanged');
 f.versions.set('item',1);
 assert.ok(await f.get(f.grant('item')));
 assert.equal(f.decodes.length,2,'file identity changed');
 f.reset();
 assert.ok(await f.get(f.grant('item')));
 assert.equal(f.decodes.length,3,'no cross-library cache');
});
test('queue is bounded and abandoned work does not spawn another decoder until close',async()=>{
 const starts=[],resolvers=[];
 const f=fixture({limits:{concurrency:1,maxQueued:1},decode:(_p,_s,signal)=>new Promise(resolve=>{
  starts.push(signal);resolvers.push(resolve);
 })});
 const cancel=new AbortController();
 const first=f.get(f.grant('first'),cancel.signal);
 await until(()=>starts.length===1);
 const second=f.get(f.grant('second'));
 assert.equal(await f.get(f.grant('full')),null);
 cancel.abort();
 assert.equal(await first,null);
 assert.equal(starts[0].aborted,true);
 await pause();
 assert.equal(starts.length,1);
 resolvers.shift()(null);
 await until(()=>starts.length===2);
 resolvers.shift()(png());
 assert.ok(await second);
});
test('stale decode and failed codec are isolated; encoded LRU stays within its budget',async()=>{
 const f=fixture({limits:{maxBytes:72,maxEntries:1},decode:async(file)=>{
  if(file.endsWith('/bad'))throw Error('fixture codec failed');
  if(file.endsWith('/stale'))f.versions.set('stale',1);
  return png();
 }});
 assert.equal(await f.get(f.grant('bad')),null);
 assert.equal(await f.get(f.grant('stale')),null);
 const a=f.grant('a'),b=f.grant('b');
 assert.ok(await f.get(a));assert.ok(await f.get(b));assert.ok(await f.get(a));
 assert.equal(f.decodes.filter(x=>x.endsWith('/a')).length,2);
});

test('two persistent bounded workers reuse split frames, recycle, and restart on abort or malformed output',async t=>{
 const {EventEmitter}=require('node:events'),{PassThrough}=require('node:stream');
 const path=require('node:path');
 const workers=[],requests=[];
 const pool=new ThumbnailWorkerPool(path.resolve('trusted-exe'),{recycle:2,spawnWorker(_exe,args,options){
  assert.deepEqual(args,['exchange-native','thumbnail-worker']);
  assert.equal(options.shell,false);
  const c=Object.assign(new EventEmitter(),{stdin:new PassThrough(),stdout:new PassThrough(),killed:0,kill(){
   this.killed++;queueMicrotask(()=>this.emit('close',1));return true;
  }});
  c.stdin.on('data',part=>requests.push({worker:c,payload:JSON.parse(part.toString())}));
  workers.push(c);return c;
 }});
 t.after(()=>pool.reset());
 const file=path.resolve('fixture.png'),signal=()=>new AbortController().signal;
 const reply=(child,bytes)=>{
  const header=Buffer.alloc(4);header.writeUInt32BE(bytes.length);
  child.stdout.write(header.subarray(0,2));child.stdout.write(Buffer.concat([header.subarray(2),bytes.subarray(0,3)]));
  child.stdout.write(bytes.subarray(3));
 };
 const first=pool.decode(file,128,signal()),second=pool.decode(file,256,signal());
 assert.equal(workers.length,2);
 assert.equal(await pool.decode(file,128,signal()),null,'no concurrent third process');
 assert.equal(await pool.decode('relative.png',128,signal()),null);
 assert.deepEqual(requests.map(r=>r.payload),[{path:file,size:128},{path:file,size:256}]);
 reply(workers[0],png());reply(workers[1],Buffer.alloc(0));
 assert.ok((await first).equals(png()));assert.equal(await second,null,'per-file decoder failure leaves worker usable');
 const again=pool.decode(file,128,signal());
 assert.equal(workers.length,2,'existing worker reused');
 reply(workers[0],png());assert.ok(await again);assert.equal(workers[0].killed,1,'fixed work limit recycles process');
 const abort=new AbortController(),third=pool.decode(file,128,abort.signal);
 assert.equal(workers.length,3);abort.abort();assert.equal(await third,null);assert.equal(workers[2].killed,1);
 const invalid=pool.decode(file,128,signal());
 assert.equal(workers.length,4);
 const oversized=Buffer.alloc(4);oversized.writeUInt32BE(0x7fffffff);workers[3].stdout.write(oversized);
 assert.equal(await invalid,null);assert.equal(workers[3].killed,1);
 const after=pool.decode(file,128,signal());
 assert.equal(workers.length,5);reply(workers[4],png());assert.ok(await after);
 pool.reset();assert.equal(workers[1].killed,1);assert.equal(workers[4].killed,1);
});

test('latest visible work runs ahead of speculation; cancelled transfers cannot reappear or churn a running worker',async()=>{
 const starts=[],resolve=new Map();
 const f=fixture({limits:{concurrency:1,maxQueued:4},decode:(file,_size,signal)=>new Promise(done=>{
  const id=file.split('/').at(-1);starts.push({id,signal});resolve.set(id,done);
 })});
 const thumbs=f.thumbs;
 const owner={};thumbs.current=client=>client===owner;
 const grant=(id,priority)=>thumbs.grant(owner,{id,size:128,priority}).url;
 const get=url=>thumbs.get(token({url}));
 const update=(url,priority,sequence=1)=>thumbs.updateDemand(owner,{url,priority,sequence});
 const old=grant('same',2),oldRun=get(old);
 await until(()=>starts.length===1);
 const passed=grant('passed',2),passedRun=get(passed);
 const speculative=grant('ahead',1),speculativeRun=get(speculative);
 assert.equal(update(speculative,1,2),true);
 assert.equal(update(speculative,2,1),false,'late update cannot usurp visible priority');
 const fresh=grant('same',2),freshRun=get(fresh);
 assert.notEqual(old,fresh,'each managed request has a new opaque URL');
 assert.equal(thumbs.updateDemand({}, {url:passed,priority:0,sequence:1}),false);
 for(const input of [{url:passed,priority:'0'},{url:passed,priority:0,path:'bad'},{url:'rs-media://local/not-thumb',priority:0}]){
  assert.equal(thumbs.updateDemand(owner,input),false);
 }
 assert.equal(update(old,0),true);
 assert.equal(await oldRun,null);
 assert.equal(starts[0].signal.aborted,false,'finish at most the current short native decode');
 assert.equal(update(passed,0),true);
 assert.equal(await passedRun,null);
 assert.equal(update(passed,2),false,'revoked request cannot be resurrected');
 assert.equal(await get(passed),null);
 resolve.get('same')(png());await until(()=>starts.length===2);
 assert.equal(starts[1].id,'same','latest visible outranks queued lookahead');
 resolve.get('same')(png());assert.ok(await freshRun);
 await until(()=>starts.length===3);
 assert.equal(starts[2].id,'ahead','speculation resumes when no visible task remains');
 resolve.get('ahead')(png());assert.ok(await speculativeRun);
 thumbs.invalidate();
 assert.equal(update(fresh,2),false,'catalog invalidation revokes prior demand');
 const consumed=grant('consumed',2);thumbs.retire(token({url:consumed}));assert.equal(await get(consumed),null);
});
