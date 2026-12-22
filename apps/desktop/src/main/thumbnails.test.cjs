'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const {Thumbnails,validPng}=require('./thumbnails.cjs');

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
