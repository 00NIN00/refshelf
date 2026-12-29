'use strict';
const assert=require('node:assert/strict');
const {EventEmitter}=require('node:events');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {test}=require('node:test');

test('reveal, default association and one argv custom player use the verified media path',async()=>{
 const {openOriginal}=require('./open-original.cjs');
 const dir=await fs.mkdtemp(path.join(os.tmpdir(),'refshelf-open-test-'));
 const media=path.join(dir,"кино & тест (1).mp4"),exe=path.join(dir,'Synthetic & Player.exe');
 const calls=[];
 const shell={
  showItemInFolder(original){calls.push(['reveal',original])},
  async openPath(original){calls.push(['default',original]);return ''},
 };
 const spawn=(...args)=>{
  calls.push(['spawn',...args]);
  const child=new EventEmitter();
  child.unref=()=>calls.push(['unref']);
  setImmediate(()=>child.emit('spawn'));
  return child;
 };
 try{
  await fs.writeFile(exe,'Not executed; spawn is mocked',{mode:0o700});
  if(process.platform!=='win32')await fs.chmod(exe,0o700);
  await openOriginal({shell},'reveal',media);
  await openOriginal({shell},'default',media);
  await openOriginal({shell,spawn},'custom',media,exe);
  assert.deepEqual(calls,[
   ['reveal',media],['default',media],
   ['spawn',exe,[media],{shell:false,stdio:'ignore',detached:true}],
   ['unref'],
  ]);
 }finally{await fs.unlink(exe);await fs.rmdir(dir)}
});

test('rejects unsafe input and player candidates, reports launch failures, and checks session after awaits',async()=>{
 const {openOriginal,safeOriginalPath}=require('./open-original.cjs');
 const media=path.resolve('example.gif'),exe=path.resolve('player.exe');
 const block=()=>assert.fail('Untrusted input must not reach the shell');
 const shell={showItemInFolder:block,openPath:block};
 const assertCurrent=()=>{throw Error('Library changed')};
 const validExe=async()=>({isFile:()=>true,isSymbolicLink:()=>false,mode:0o700});
 for(const value of [undefined,'relative.gif',media+'.exe',media+':other',media+'\0',
  path.dirname(media)+path.sep+'..'+path.sep+'other.gif',media+path.sep]){
  await assert.rejects(openOriginal({shell},'reveal',value),/Invalid original/);
 }
 if(process.platform==='win32'){
  assert.equal(safeOriginalPath('\\\\?\\'+media),media);
  for(const name of ['\\\\.\\C:\\frame.gif','\\\\?\\GLOBALROOT\\Device\\HarddiskVolume1\\frame.gif',
   '\\\\server\\share\\frame.gif','\\frame.gif','C:\\temp\\nul.gif','C:\\temp \\frame.gif']){
   await assert.rejects(openOriginal({shell},'reveal',name),/Invalid original/);
  }
 }
 await assert.rejects(openOriginal({shell},'other',media),/Invalid original action/);
 await assert.rejects(openOriginal({shell},'default',media,exe),/Invalid original action/);
 await assert.rejects(openOriginal({shell,spawn:block},'custom',media,'player.exe'),/Invalid executable/);
 await assert.rejects(openOriginal({shell,spawn:block},'custom',media,path.resolve('player.cmd')),/Invalid executable/);
 await assert.rejects(openOriginal({shell,spawn:block,lstat:async()=>({isFile:()=>false,isSymbolicLink:()=>false})},'custom',media,exe),/Invalid executable/);
 await assert.rejects(openOriginal({shell,spawn:block,lstat:async()=>({isFile:()=>true,isSymbolicLink:()=>true})},'custom',media,exe),/Invalid executable/);
 await assert.rejects(openOriginal({shell:{openPath:async()=>media}},'default',media),error=>error.message==='Default app could not open the file');
 await assert.rejects(openOriginal({shell,spawn:block,lstat:validExe,assertCurrent},'custom',media,exe),/Library changed/);
 await assert.rejects(openOriginal({shell,lstat:validExe,spawn:()=>{
  const child=new EventEmitter();setImmediate(()=>child.emit('error',Error(exe)));return child;
 }},'custom',media,exe),error=>error.message==='Selected app could not start');
});
