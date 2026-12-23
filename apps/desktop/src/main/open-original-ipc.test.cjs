'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const path=require('node:path');
const vm=require('node:vm');
test('external original opening requires a trusted matching one-use menu click',async()=>{
 const source=await fs.readFile(path.join(__dirname,'../preload/index.cjs'),'utf8');
 const listeners=new Map(),calls=[];let api,now=100;
 vm.runInNewContext(source,{process:{platform:'win32'},require:(n)=>{assert.equal(n,'electron');return {
  contextBridge:{exposeInMainWorld(_name,x){api=x}},webUtils:{},ipcRenderer:{on(){},invoke(channel,params){calls.push([channel,params]);return Promise.resolve({ok:true,value:{cancelled:false}})}}}},
  window:{addEventListener:(name,fn)=>listeners.set(name,fn)},performance:{now:()=>now},setTimeout,clearTimeout,console});
 assert.equal(api.platform,'win32');
 const params={id:'fixture',action:'reveal'};
 const click=(trusted,action='reveal')=>listeners.get('click')({isTrusted:trusted,composedPath:()=>[{getAttribute:n=>n==='data-rs-open-original'?action:n==='data-rs-open-id'?'fixture':null}]});
 assert.equal(typeof api.openOriginal,'function');
 await assert.rejects(api.openOriginal(params),/gesture/i);
 click(false);await assert.rejects(api.openOriginal(params),/gesture/i);
 click(true);await assert.rejects(api.openOriginal({id:'another',action:'reveal'}),/gesture/i);
 click(true);await assert.rejects(api.openOriginal({...params,path:'C:\\bad.exe'}),/gesture/i);
 click(true);assert.deepEqual(await api.openOriginal(params),{cancelled:false});
 assert.equal(calls.length,1);assert.equal(calls[0][0],'rs:open-original');assert.equal(JSON.stringify(calls[0][1]),JSON.stringify(params));
 await assert.rejects(api.openOriginal(params),/gesture/i);
 click(true);now+=1100;await assert.rejects(api.openOriginal(params),/gesture/i);
});
