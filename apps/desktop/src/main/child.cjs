'use strict';
const {spawn}=require('node:child_process');
const readline=require('node:readline');
class Core {
 constructor(exe,folder,notify){
  this.seq=0;this.pending=new Map();this.closed=false;
  this.child=spawn(exe,['serve',folder],{shell:false,windowsHide:true,stdio:['pipe','pipe','ignore']});
  this.lines=readline.createInterface({input:this.child.stdout,crlfDelay:Infinity});
  this.lines.on('line',line=>{
   let m;try{m=JSON.parse(line)}catch{return this.stop(Error('Invalid JSON from RefShelf CLI'))}
   if(m.event==='catalog.changed'){notify(m.data);return}
   const p=this.pending.get(m.id);if(!p)return;this.pending.delete(m.id);
   if(m.error)p.reject(Error(String(m.error.code)+': '+String(m.error.message)));
   else p.resolve(m.result);
  });
  this.child.on('error',e=>this.stop(e));this.child.on('close',()=>this.stop(Error('RefShelf CLI stopped')));
  this.child.stdin.on('error',e=>this.stop(e));
 }
 request(method,params={}){
  if(this.closed)return Promise.reject(Error('RefShelf CLI is not running'));
  if(this.pending.size>=512)return Promise.reject(Error('Too many pending requests'));
  const id=String(++this.seq),frame=JSON.stringify({id,method,params})+'\n';
  if(Buffer.byteLength(frame)>1024*1024)return Promise.reject(Error('Request exceeds 1 MiB'));
  return new Promise((resolve,reject)=>{this.pending.set(id,{resolve,reject});this.child.stdin.write(frame,'utf8',e=>{if(e)this.stop(e)});});
 }
 stop(reason=Error('Library closed')){
  if(this.closed)return;this.closed=true;
  this.lines.close();this.child.stdin.destroy();this.child.kill();
  for(const p of this.pending.values())p.reject(reason);this.pending.clear();
 }
}
module.exports={Core};
