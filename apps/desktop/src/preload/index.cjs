'use strict';
const {contextBridge,ipcRenderer,webUtils}=require('electron');
let pendingDrop,pasteUntil=0,copyUntil=0,dragUntil=0;
const clock=()=>performance.now();
window.addEventListener('drop',ev=>{
 if(ev.isTrusted)pendingDrop={files:Array.from(ev.dataTransfer?.files??[]),until:clock()+1000};
},true);
window.addEventListener('dragstart',ev=>{if(ev.isTrusted)dragUntil=clock()+1000;},true);
window.addEventListener('keydown',ev=>{
 if(!ev.isTrusted||!(ev.ctrlKey||ev.metaKey)||ev.altKey||ev.repeat)return;
 const target=ev.target;
 if(target?.isContentEditable||target?.closest?.('input,textarea,select,[role="textbox"]'))return;
 const key=ev.key.toLowerCase();
 if(key==='v'&&!ev.shiftKey)pasteUntil=clock()+1000;
 if(key==='c'&&!window.getSelection()?.toString())copyUntil=clock()+1000;
},true);
async function stageDroppedFiles(){
 const drop=pendingDrop;pendingDrop=null;
 if(!drop||clock()>drop.until||!drop.files.length||drop.files.length>512)return {picks:[],failed:[{code:'unsupported_drop',message:'Drop supported files from another application.'}]};
 const paths=[],virtual=[],failed=[];
 for(const file of drop.files){
  try{const source=webUtils.getPathForFile(file);if(source)paths.push(source);else virtual.push(file);}
  catch{failed.push({code:'unsupported_drop',message:'Dropped item has no file bytes.'});}
 }
 const physical=paths.length?await ipcRenderer.invoke('rs:drop-paths',paths):{picks:[],failed:[]};
 const picks=physical.picks;failed.push(...physical.failed);
 for(const file of virtual){
  let token;
  try{
   token=await ipcRenderer.invoke('rs:drop-begin',file.name,file.size);
   for(let pos=0;pos<file.size;pos+=1024*1024){
    const data=new Uint8Array(await file.slice(pos,pos+1024*1024).arrayBuffer());
    await ipcRenderer.invoke('rs:drop-append',token,pos,data);
   }
   picks.push(await ipcRenderer.invoke('rs:drop-finish',token));token=null;
  }catch{failed.push({name:file.name,code:'unsupported_drop',message:'Dropped file could not be staged or exceeded the size limit.'});}
  finally{if(token)await ipcRenderer.invoke('rs:drop-abort',token).catch(()=>{});}
 }
 return {picks,failed};
}
contextBridge.exposeInMainWorld('refshelf',Object.freeze({
 request:(method,params={})=>ipcRenderer.invoke('rs:request',method,params),
 pickLibrary:(options)=>ipcRenderer.invoke('rs:library',options),
 pickImportFiles:()=>ipcRenderer.invoke('rs:imports'),
 releaseImportFiles:(handles)=>ipcRenderer.invoke('rs:release-imports',handles),
 stageDroppedFiles,
 pasteMedia:()=>{
  if(pasteUntil<=clock())return Promise.reject(Error('Paste requires a keyboard gesture'));
  pasteUntil=0;return ipcRenderer.invoke('rs:paste-media');
 },
 copyMedia:(params)=>{
  if(copyUntil<=clock())return Promise.reject(Error('Copy requires a keyboard gesture'));
  copyUntil=0;return ipcRenderer.invoke('rs:copy-media',params);
 },
 prepareMediaDrag:(params)=>ipcRenderer.invoke('rs:prepare-media-drag',params),
 startMediaDrag:(params)=>{if(dragUntil<=clock())return Promise.reject(Error('Drag requires a gesture'));dragUntil=0;return ipcRenderer.invoke('rs:start-media-drag',params);},
 onCatalogChanged:(fn)=>{if(typeof fn!=='function')throw Error('Callback required');const listener=(_event,data)=>fn(data);ipcRenderer.on('rs:changed',listener);return ()=>ipcRenderer.removeListener('rs:changed',listener);}
}));
