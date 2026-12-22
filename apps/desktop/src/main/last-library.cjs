'use strict';
const fs=require('node:fs/promises');
const path=require('node:path');
const {randomUUID}=require('node:crypto');

const FILENAME='last-library.json', MAX_BYTES=16*1024;
function validRecord(record) {
 if(!record||typeof record!=='object'||Array.isArray(record)||Object.keys(record).length!==2||
    typeof record.directory!=='string'||!path.isAbsolute(record.directory)||/[\u0000-\u001f]/u.test(record.directory)||
    typeof record.id!=='string'||!(/^[a-z0-9_-]{1,128}$/iu.test(record.id)))return false;
 if(process.platform!=='win32')return true;
 const directory=record.directory.replace(/\//gu,'\\');
 // A current-drive-relative path and Win32 device namespaces aren't libraries.
 if(directory.startsWith('\\\\?\\'))
  return /^(?:[a-z]:\\|UNC\\[^\\]+\\[^\\]+(?:\\|$))/iu.test(directory.slice(4));
 return /^[a-z]:\\/iu.test(directory)||/^\\\\[^\\.][^\\]*\\[^\\]+(?:\\|$)/u.test(directory);
}

async function readLastLibrary(profile) {
 let handle;
 try{
  const file=path.join(profile,FILENAME),before=await fs.lstat(file,{bigint:true});
  if(!before.isFile()||before.isSymbolicLink()||before.size<1n||before.size>BigInt(MAX_BYTES))return null;
  handle=await fs.open(file,'r');
  const current=await handle.stat({bigint:true});
  if(!current.isFile()||current.dev!==before.dev||current.ino!==before.ino||current.size!==before.size)return null;
  const bytes=Buffer.alloc(Number(current.size)+1);
  const {bytesRead}=await handle.read(bytes,0,bytes.length,0);
  if(bytesRead!==Number(current.size))return null;
  const record=JSON.parse(bytes.toString('utf8',0,bytesRead));
  return validRecord(record)?{id:record.id,directory:record.directory}:null;
 }catch{return null;}
 finally{await handle?.close().catch(()=>{});}
}

async function rememberLastLibrary(profile,record) {
 if(!validRecord(record))return;
 const data=JSON.stringify(record)+'\n';
 if(Buffer.byteLength(data)>MAX_BYTES)return;
 await fs.mkdir(profile,{recursive:true});
 const next=path.join(profile,'.last-library-'+randomUUID()+'.tmp');
 try{
  await fs.writeFile(next,data,{flag:'wx',mode:0o600});
  await fs.rename(next,path.join(profile,FILENAME));
 }finally{await fs.unlink(next).catch(()=>{});}
}
module.exports={readLastLibrary,rememberLastLibrary};
