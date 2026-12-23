'use strict';
const fs=require('node:fs/promises');
const {spawn:spawnProcess}=require('node:child_process');

const mediaExtension=/\.(?:jpe?g|jfif|png|gif|webp|hei[cf]|mp4|webm)$/iu;
const exeExtension=/\.exe$/iu;
const reserved=/^(?:con|prn|aux|nul|conin\$|conout\$|com[1-9¹²³]|lpt[1-9¹²³])(?:\s*\.|$)/iu;
function localPath(value,extension){
 if(typeof value!=='string'||value.length>32767)return null;
 const windows=process.platform==='win32',prefix='\\\\?\\';
 let p=value;
 if(windows){
  p=p.replaceAll('/','\\');
  if(p.startsWith(prefix))p=p.slice(prefix.length);
  if(!/^[a-z]:\\/iu.test(p))return null; // No UNC, device namespace, or drive-relative path.
 }else if(!p.startsWith('/'))return null;
 const parts=p.slice(windows?3:1).split(windows?'\\':'/');
 if(parts.some(part=>!part||/[<>:"/\\|?*\x00-\x1f]/u.test(part)||/[ .]$/u.test(part)||windows&&reserved.test(part)))return null;
 if(!extension.test(parts.at(-1)))return null;
 // Ordinary shell paths are better supported; retain a namespace for long local paths.
 return windows&&p.length>=260?prefix+p:p;
}
function safeOriginalPath(value){return localPath(value,mediaExtension);}

async function openOriginal({shell,spawn=spawnProcess,lstat=fs.lstat,assertCurrent=()=>{}},action,originalPath,executable){
 if(!['reveal','default','custom'].includes(action)||action!=='custom'&&executable!==undefined)throw Error('Invalid original action');
 const original=safeOriginalPath(originalPath);
 if(!original)throw Error('Invalid original path');
 if(action==='custom'){
  const exe=localPath(executable,process.platform==='win32'?exeExtension:/^.+$/u);
  if(!exe)throw Error('Invalid executable');
  const st=await lstat(exe).catch(()=>null);
  if(!st?.isFile()||st.isSymbolicLink()||(process.platform!=='win32'&&!(st.mode&0o111)))throw Error('Invalid executable');
  assertCurrent(); // The picker and asynchronous validation never authorize a stale generation.
  await new Promise((resolve,reject)=>{
   const failure=()=>reject(Error('Selected app could not start'));
   let child;
   try{child=spawn(exe,[original],{shell:false,stdio:'ignore',detached:true});}catch{failure();return;}
   child.once('error',failure);
   child.once('spawn',()=>{child.unref();resolve();});
  });
  return;
 }
 assertCurrent();
 if(action==='reveal'){
  try{shell.showItemInFolder(original);}catch{throw Error('Explorer could not show the file');}
 }else{
  let error;
  try{error=await shell.openPath(original);}catch{throw Error('Default app could not open the file');}
  if(error!=='')throw Error('Default app could not open the file');
 }
}
module.exports={openOriginal,safeOriginalPath};
