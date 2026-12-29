'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {spawn}=require('node:child_process');
const {Core}=require('./child.cjs');
const fixture=String.raw `
const fs=require('node:fs'),path=require('node:path'),readline=require('node:readline');
const dir=process.argv[1],mode=process.argv[2],data=path.join(dir,'catalog.txt'),seen=path.join(dir,'seen.txt');
if(mode==='startup-error'){
 process.stderr.write(JSON.stringify({error:{code:'recovery_required',message:'private-path must-not-leak'}})+'\n');
 process.exitCode=9;
}else{
 const reply=(id,result)=>process.stdout.write(JSON.stringify({id,result})+'\n');
 readline.createInterface({input:process.stdin}).on('line',line=>{
  const {id,method}=JSON.parse(line);
  if(method==='write'){
   fs.appendFileSync(seen,'write\n');
   if(mode==='after')fs.appendFileSync(data,'committed\n');
   process.exit(17);
  }
  if(method==='item.import'){
   const emit=(request,data)=>process.stdout.write(JSON.stringify({event:'import.progress',id:request,data})+'\n');
   const start={phase:'starting',file_index:0,total_files:2,completed_files:0};
   emit('elsewhere',start);emit(id,{...start,total_files:99});emit(id,{...start,phase:'private/path'});
   emit(id,{...start,phase:'copying',bytes_done:8,bytes_total:1});
   emit(id,{...start,phase:'validating',bytes_done:1,bytes_total:2});
   emit(id,{...start,phase:'verifying',bytes_done:1});
   emit(id,{...start,path:'private fixture path',name:'private filename'});
   emit(id,{...start,phase:'copying',bytes_done:1,bytes_total:8,directory:'private fixture folder'});
   if(mode==='progress-loss')process.exit(19);
   reply(id,{added:1});
   emit(id,{...start,phase:'finished',completed_files:1});
   return;
  }
  if(method==='source.scan'){
   const emit=(request,data)=>process.stdout.write(JSON.stringify({event:'source.progress',id:request,data})+'\n');
   emit('elsewhere',{phase:'indexing',attempted:99});
   emit(id,{phase:'discovering',attempted:0,path:'must not leak'});
   emit(id,{phase:'indexing',attempted:3,source_count:2,source_index:1,source_attempted:3,source_total:7,path:'private'});
   emit(id,{phase:'indexing',attempted:4,source_count:2,source_index:1,source_attempted:8,source_total:7});
   emit(id,{phase:'discovering',attempted:7,source_count:2,source_index:3});
   emit(id,{phase:'discovering',attempted:7,source_count:2,source_index:2,source_total:10});
   emit(id,{phase:'discovering',attempted:7,source_count:2,source_index:2});
   emit(id,{phase:'indexing',attempted:7,source_count:2,source_index:2,source_attempted:0,source_total:0});
   emit(id,{phase:'indexing',attempted:2});
   emit(id,{phase:'fake',attempted:7});
   emit(id,{phase:'indexing',attempted:4.5});
   reply(id,{scanned:2,failures:[]});
   emit(id,{phase:'indexing',attempted:4});
   return;
  }
  if(method==='hang')return;
  if(method==='stale'){
   process.stdout.write(JSON.stringify({id,error:{code:'stale_page',message:'Page revision is stale'}})+'\n');return;
  }
  reply(id,method==='inspect'?(fs.existsSync(data)?fs.readFileSync(data,'utf8'):''):{version:1});
 });
}
`;
async function session(t){
 const dir=await fs.mkdtemp(path.join(os.tmpdir(),'refshelf-core-'));
 const clients=[];
 t.after(async()=>{
  for(const client of clients)client.stop();
  const [target,base]=await Promise.all([fs.realpath(dir),fs.realpath(os.tmpdir())]);
  if(path.dirname(target)===base&&path.basename(target).startsWith('refshelf-core-'))await fs.rm(target,{recursive:true,force:true});
 });
 return {dir,open(mode,lost){
  const client=new Core(process.execPath,dir,()=>{},lost,{
   spawn:(_exe,_args,opts)=>spawn(process.execPath,['-e',fixture,dir,mode],opts),
  });
  clients.push(client);return client;
 }};
}
test('startup keeps the safe Rust code but never stderr content',async t=>{
 const s=await session(t),lost=[];
 const client=s.open('startup-error',error=>lost.push(error));
 await assert.rejects(client.request('protocol.info',{}, {timeoutMs:2000}),e=>e.code==='recovery_required'&&!e.message.includes('private-path'));
 assert.equal(client.closed,true);assert.equal(lost.length,1);assert.equal(client.pending.size,0);
});
for(const phase of ['before','after']){
 test('lost response '+phase+' a synthetic commit is not replayed; a fresh child sees durable state',async t=>{
  const s=await session(t),lost=[],client=s.open(phase,error=>lost.push(error));
  await client.request('protocol.info');client.ready=true;
  const requests=[client.request('write'),client.request('inspect')];
  for(const outcome of await Promise.allSettled(requests)){
   assert.equal(outcome.status,'rejected');assert.equal(outcome.reason.code,'core_disconnected');
  }
  assert.equal(lost.length,1);assert.equal(client.pending.size,0);
  await assert.rejects(client.request('write'),e=>e.code==='core_disconnected');
  const reopened=s.open('reader',()=>assert.fail('explicit stop must not report a failure'));
  await reopened.request('protocol.info');reopened.ready=true;
  assert.equal(await reopened.request('inspect'),phase==='after'?'committed\n':'');
  assert.equal(await fs.readFile(path.join(s.dir,'seen.txt'),'utf8'),'write\n');
 });
}
test('a stale RPC is nonterminal; a bounded idle request closes once and rejects all pending',async t=>{
 const s=await session(t),lost=[],client=s.open('reader',error=>lost.push(error));
 await client.request('protocol.info');client.ready=true;
 await assert.rejects(client.request('stale'),e=>e.code==='stale_page');
 assert.equal(client.closed,false);assert.equal(lost.length,0);
 const result=await Promise.allSettled([client.request('hang',{}, {timeoutMs:100}),client.request('hang')]);
 assert.ok(result.every(x=>x.status==='rejected'&&x.reason.code==='core_timeout'));
 assert.equal(client.pending.size,0);assert.equal(lost.length,1);
});
test('desktop disconnect revokes a generation and reopens only the approved library',async t=>{
 const s=await session(t);
 const file=path.join(s.dir,'sample.png');
 await fs.writeFile(file,Buffer.from('89504e470d0a1a0a00000000','hex'));
 const vm=require('node:vm'),{EventEmitter}=require('node:events'),{createRequire}=require('node:module');
 const mainPath=path.join(__dirname,'index.cjs'),requireMain=createRequire(mainPath);
 const handlers=new Map(),protocols=new Map(),connections=[],events=[],chooser=[],replies=[],native=[],fatal=[],bulkCalls=[],sourceCalls=[];
 let failNext=null,libraryId='library-one',win,quits=0,importRun,bulkRun,scanRun,sourceConfirm=0;
 class BrowserWindow extends EventEmitter{
  constructor(options){super();assert.equal(path.basename(options.icon),'refshelf.png');win=this;this.gone=false;this.webContents=Object.assign(new EventEmitter(),{
   mainFrame:{url:'refshelf://app/index.html'},isDestroyed:()=>this.gone,setWindowOpenHandler(){},
   send(channel,data){events.push({channel,data});},startDrag(args){native.push(args);},
  });}
  removeMenu(){} isDestroyed(){return this.gone;} isFocused(){return true;} loadURL(){}
 }
 class TestCore{
  constructor(_exe,folder,notify,lost){this.folder=folder;this.notify=notify;this.lost=lost;this.closed=false;this.pending=new Map();connections.push(this);}
  async request(method,p={},options={}){
   if(method.startsWith('source.')){
    sourceCalls.push([method,p]);
    const row={id:'fixture-source',path:s.dir,enabled:true,generation:1,availability:'online'};
    if(method==='source.list')return [row];
    if(method==='source.add')return row;
    if(method==='source.scan')return new Promise(resolve=>{scanRun={options,resolve};});
    if(method==='source.remove')return {removed:p.id};
   }
   if(method==='item.import')return new Promise(resolve=>{importRun={p,options,resolve};});
   if(method==='item.metadata'){
    bulkCalls.push({method,p});
    return {total:2,favorite_count:1,note:{kind:'mixed'},catalog_revision:1};
   }
   if(method==='item.edit_many'){
    bulkCalls.push({method,p});
    return new Promise(resolve=>{bulkRun={resolve};});
   }
   if(method==='protocol.info'){if(failNext){const error=failNext;failNext=null;throw error;}return {version:1};}
   if(method==='library.info')return {library_id:libraryId,catalog_revision:1};
   if(method==='item.preview')return {path:file,media_type:'image'};
   if(method==='exchange.resolve')return {files:p.ids.map(id=>({id,path:file})),lease:'fixture-lease',failed:[]};
   return {ok:true};
  }
  fail(error){this.closed=true;this.lost(error);}
  stop(){this.closed=true;}
 }
 const child=requireMain('./child.cjs');
 const app=Object.assign(new EventEmitter(),{setAppUserModelId(id){assert.equal(id,'org.refshelf.RefShelf')},commandLine:{hasSwitch:()=>true,getSwitchValue:()=>''},isPackaged:false,whenReady:()=>Promise.resolve(),quit(){quits++;}});
 const electron={app,BrowserWindow,dialog:{showErrorBox:(...args)=>fatal.push(args),showMessageBox:async()=>({response:sourceConfirm}),showOpenDialog:async(_w,opt)=>{
  const choices=opt.properties.includes('openFile')?[file]:[s.dir];chooser.push(opt.properties);return {canceled:false,filePaths:choices};
 }},protocol:{registerSchemesAsPrivileged(){},handle:(name,fn)=>protocols.set(name,fn)},ipcMain:{handle:(ch,fn)=>handlers.set(ch,fn),on:(ch,fn)=>handlers.set(ch,fn)},
  nativeImage:{createFromBitmap:()=>({isEmpty:()=>false}),createThumbnailFromPath:async()=>null},
  session:{defaultSession:{setPermissionRequestHandler(){},setPermissionCheckHandler(){},on(){}}}};
 const source=await fs.readFile(mainPath,'utf8');
 vm.runInNewContext(source,{require:(id)=>id==='electron'?electron:id==='./child.cjs'?{...child,Core:TestCore}:requireMain(id),
  __dirname,Buffer,URL,Response,process,setTimeout,clearTimeout,clearInterval,setInterval:()=>({unref(){}})});
 await new Promise(resolve=>setImmediate(resolve));
 const ipc=(channel,...args)=>handlers.get(channel)({sender:win.webContents,senderFrame:win.webContents.mainFrame,reply:(...data)=>replies.push(data)},...args);
 const fresh=await ipc('rs:restore-library');
 assert.equal(fresh.ok,true);assert.equal(fresh.value,null);assert.equal(chooser.length,0);
 const open=await ipc('rs:library',{mode:'open'});
 assert.equal(open.ok,true);assert.equal(open.value.id,'library-one');assert.equal(connections.length,1);
 assert.ok(handlers.has('rs:list-sources'),'desktop source operations are explicit IPC methods');
 assert.equal((await ipc('rs:list-sources')).value[0].availability,'online');
 assert.equal((await ipc('rs:request','source.add',{path:'renderer path'})).ok,false);
 assert.equal((await ipc('rs:connect-source','renderer path')).ok,false);
 assert.equal((await ipc('rs:scan-sources',{path:'renderer path'},'1')).ok,false);
 assert.equal((await ipc('rs:disconnect-source',{id:'fixture-source',path:'renderer path'})).ok,false);
 assert.equal(sourceCalls.length,1);
 const connect=await ipc('rs:connect-source');
 assert.equal(connect.value.id,'fixture-source');
 assert.equal(sourceCalls.at(-1)[0],'source.add');assert.equal(sourceCalls.at(-1)[1].path,s.dir);
 chooser.pop();
 const scan=ipc('rs:scan-sources',{id:'fixture-source'},'1');
 assert.equal(sourceCalls.at(-1)[0],'source.scan');
 assert.equal(sourceCalls.at(-1)[1].id,'fixture-source');
 assert.equal((await ipc('rs:leave-library')).error.code,'busy');
 assert.equal((await ipc('rs:scan-sources',{},'2')).error.code,'busy');
 assert.equal((await ipc('rs:request','item.edit_many',{ids:['a'],favorite:true})).error.code,'busy');
 const report={scanned:1,added:1,updated:1,failures:[],warnings:[]};
 scanRun.options.sourceProgress({phase:'indexing',attempted:1});
 assert.equal(events.at(-1).channel,'rs:source-progress');
 assert.equal(events.pop().data.id,'1');
 scanRun.resolve(report);assert.deepEqual((await scan).value,report);
 scanRun.options.sourceProgress({phase:'indexing',attempted:2});
 assert.equal(events.length,0);
 assert.equal((await ipc('rs:disconnect-source',{id:'fixture-source'})).value.cancelled,true);
 assert.equal(sourceCalls.some(([method])=>method==='source.remove'),false);
 sourceConfirm=1;
 assert.equal((await ipc('rs:disconnect-source',{id:'fixture-source'})).value.cancelled,false);
 assert.equal(sourceCalls.at(-1)[0],'source.remove');
 const ids=['a','b'];
 const summary=await ipc('rs:request','item.metadata',{ids});
 assert.equal(summary.ok,true);
 assert.equal(summary.value.note.kind,'mixed');
 assert.equal(summary.value.catalog_revision,1);
 for(const [method,params] of [
  ['item.metadata',{ids,folder:'not approved'}],
  ['item.metadata',{ids:[]}],
  ['item.metadata',{ids:['a',undefined]}],
  ['item.metadata',{ids:['a',,'b']}],
  ['item.metadata',{ids:['\0']}],
  ['item.metadata',{ids:['é'.repeat(65)]}],
  ['item.edit_many',{ids}],
  ['item.edit_many',{ids,favorite:true,note:''}],
  ['item.edit_many',{ids,favorite:1}],
  ['item.edit_many',{ids,note:'\0'}],
  ['item.edit_many',{ids,note:'',expected_revision:-1}],
  ['item.edit_many',{ids,note:'',expected_revision:1.5}],
  ['item.edit_many',{ids,note:'',path:'not approved'}],
 ]){
  assert.equal((await ipc('rs:request',method,params)).error.code,'invalid_params');
 }
 assert.equal((await ipc('rs:request','item.run_many',{ids})).ok,false);
 assert.equal((await ipc('rs:request','item.edit_many',{ids,favorite:true},'8')).ok,false);
 assert.equal(bulkCalls.length,1,'malformed fields never reach the active catalog');
 assert.throws(()=>handlers.get('rs:request')(
  {sender:win.webContents,senderFrame:{}},'item.edit_many',{ids,favorite:true}),/Untrusted window/);
 const favorite={ids,favorite:true,expected_revision:1};
 const edit=ipc('rs:request','item.edit_many',favorite);
 assert.equal((await ipc('rs:leave-library')).error.code,'busy','metadata writes pin the current catalog');
 bulkRun.resolve({affected:2});
 assert.deepEqual((await edit).value,{affected:2});
 const note={ids,note:''};
 const clear=ipc('rs:request','item.edit_many',note);
 bulkRun.resolve({affected:2});
 assert.deepEqual((await clear).value,{affected:2});
 assert.deepEqual(bulkCalls,[{method:'item.metadata',p:{ids}},{method:'item.edit_many',p:favorite},{method:'item.edit_many',p:note}]);
 const [pick]=await ipc('rs:imports');
 assert.equal((await ipc('rs:leave-library')).error.code,'busy','staged import must not be discarded');
 assert.equal(connections[0].closed,false);assert.equal(chooser.length,2);
 const prev=await ipc('rs:request','item.preview',{id:'fixture'});
 assert.equal(prev.ok,true);
 const oldDrag=await ipc('rs:prepare-media-drag',{ids:['fixture']});assert.ok(oldDrag.token);
 assert.equal((await protocols.get('rs-media')(new Request(prev.value.url,{method:'HEAD'}))).status,200);

 const error=new child.CoreError('core_disconnected','Connection lost');
 const old=connections[0];old.fail(error);old.fail(error);
 assert.equal(events.filter(x=>x.channel==='rs:connection-lost').length,1);assert.equal(connections.length,1);
 assert.equal((await protocols.get('rs-media')(new Request(prev.value.url,{method:'HEAD'}))).status,404);
 assert.equal((await ipc('rs:request','library.info',{})).error.code,'core_disconnected');
 assert.equal((await ipc('rs:library',{mode:'reopen',directory:'not approved'})).ok,false);
 assert.equal(connections.length,1);assert.equal(chooser.length,2);
 libraryId='unexpected';
 assert.equal((await ipc('rs:library',{mode:'reopen'})).error.code,'library_changed');
 libraryId='library-one';
 const reopened=await ipc('rs:library',{mode:'reopen'});
 assert.equal(reopened.ok,true);assert.equal(connections.length,3);assert.equal(chooser.length,2);
 assert.equal(connections[2].folder,old.folder);
 await ipc('rs:start-media-drag',oldDrag.token);assert.equal(replies.at(-1)[2].started,false);assert.equal(native.length,0);
 assert.equal((await ipc('rs:request','item.import',{sources:[{handle:pick.handle}]})).ok,false);
 assert.equal((await protocols.get('rs-media')(new Request(prev.value.url,{method:'HEAD'}))).status,404);
 old.notify({catalog_revision:999});old.fail(error);
 assert.equal(events.length,1);
 failNext=new child.CoreError('newer_schema','Safe startup text');
 assert.equal((await ipc('rs:library',{mode:'open'})).error.code,'newer_schema');
 assert.equal((await ipc('rs:request','library.info',{})).value.library_id,'library-one');
 assert.equal(events.length,1);assert.equal(connections[2].closed,false);
 const [retry]=await ipc('rs:imports');
 assert.equal((await ipc('rs:request','library.info',{},'7')).ok,false,'progress metadata is import-only');
 assert.equal((await ipc('rs:request','item.import',{sources:[{handle:retry.handle}],progress:true},'8')).ok,false,'renderer cannot opt into backend output directly');
 const previewDuringImport=protocols.get('rs-media');
 assert.equal((await previewDuringImport(new Request(retry.previewUrl,{method:'HEAD'}))).status,200,'review works before import starts');
 const importing=ipc('rs:request','item.import',{sources:[{handle:retry.handle}]},'8');
 assert.equal((await previewDuringImport(new Request(retry.previewUrl))).status,404,'review cannot reopen original while core is copying');
 const liveCatalog=await ipc('rs:request','item.preview',{id:'fixture'});
 assert.equal((await previewDuringImport(new Request(liveCatalog.value.url,{method:'HEAD'}))).status,200,'other preview routes keep existing permissions');
 assert.equal(importRun.p.progress,true);
 assert.equal(importRun.p.sources[0].path,file);
 assert.equal(importRun.options.importTotal,1);
 assert.equal((await ipc('rs:request','item.import',{sources:[{handle:retry.handle}]},'9')).error.code,'busy');
 const data={phase:'starting',file_index:0,total_files:1,completed_files:0};
 importRun.options.importProgress(data);
 assert.equal(events.at(-1).channel,'rs:import-progress');assert.equal(events.at(-1).data.id,'8');
 assert.equal(events.at(-1).data.data,data);
 importRun.resolve({added:[{id:'one',index:0,restored:false}],promoted:[],duplicate:[],failed:[]});
 assert.equal((await importing).value.added[0].source,'sample.png');
 const after=events.length;importRun.options.importProgress(data);assert.equal(events.length,after);
 const current=await ipc('rs:request','item.preview',{id:'fixture'});
 assert.equal((await protocols.get('rs-media')(new Request(current.value.url,{method:'HEAD'}))).status,200);

 win.webContents.emit('render-process-gone',{}, {reason:'clean-exit'});
 assert.equal(connections[2].closed,false);
 win.webContents.emit('render-process-gone',{}, {reason:'crashed',diagnostic:'must-not-expose-private-detail'});
 win.webContents.emit('render-process-gone',{}, {reason:'killed'});
 await new Promise(resolve=>setImmediate(resolve));
 assert.equal(connections[2].closed,true);assert.equal(quits,1);assert.equal(fatal.length,1);
 assert.ok(!JSON.stringify(fatal).includes('must-not-expose'));
 assert.equal((await protocols.get('rs-media')(new Request(current.value.url,{method:'HEAD'}))).status,404);
 assert.throws(()=>ipc('rs:request','library.info',{}),/Untrusted window/);
});

test('portable main rejects incomplete resources and never shows raw startup errors',async t=>{
 const s=await session(t);
 const resources=path.join(s.dir,'Портативная сборка с пробелами','resources');
 const root=path.join(resources,'app');
 await fs.mkdir(path.join(root,'dist'),{recursive:true});
 await fs.writeFile(path.join(root,'dist','index.html'),'<!doctype html><title>Fixture</title>');
 await fs.mkdir(path.join(root,'src','preload'),{recursive:true});
 await fs.writeFile(path.join(root,'src','preload','index.cjs'),'module.exports = {};');
 const vm=require('node:vm'),{EventEmitter}=require('node:events'),{createRequire}=require('node:module');
 const mainPath=path.join(__dirname,'index.cjs'),requireMain=createRequire(mainPath);
 const source=await fs.readFile(mainPath,'utf8');
 function launch(failLoad=false){
  let windows=0,display;
  const quit=new Promise(resolve=>{
   const app=Object.assign(new EventEmitter(),{setAppUserModelId(id){assert.equal(id,'org.refshelf.RefShelf')},commandLine:{hasSwitch:()=>true,getSwitchValue:()=>''},isPackaged:true,whenReady:()=>Promise.resolve(),quit:resolve});
   class BrowserWindow extends EventEmitter{
    constructor(){super();windows++;this.webContents=Object.assign(new EventEmitter(),{setWindowOpenHandler(){}});}
    removeMenu(){} isDestroyed(){return false;}
    loadURL(){return failLoad?Promise.reject(Error('must-not-expose-private-path')):Promise.resolve();}
   }
   const electron={app,BrowserWindow,dialog:{showErrorBox(title,message){display={title,message};}},
    protocol:{registerSchemesAsPrivileged(){},handle(){}},ipcMain:{handle(){},on(){}},
    session:{defaultSession:{setPermissionRequestHandler(){},setPermissionCheckHandler(){},on(){}}}};
   vm.runInNewContext(source,{require:(id)=>id==='electron'?electron:requireMain(id),__dirname:path.join(root,'src','main'),
    process:{resourcesPath:resources,platform:'win32'},Buffer,URL,Response,setTimeout,clearTimeout,clearInterval,setInterval:()=>({unref(){}})});
  });
  return {sample:()=>({windows,display}),quit};
 }
 async function checkedExit(app){
  let timeout;
  try{await Promise.race([app.quit,new Promise((_,reject)=>{timeout=setTimeout(()=>reject(Error('No startup error dialog')),500);})]);}
  finally{clearTimeout(timeout);}
  return app.sample();
 }
 const missing=await checkedExit(launch());
 assert.equal(missing.windows,0);assert.equal(missing.display.title,'RefShelf');assert.match(missing.display.message,/распакуйте/iu);
 assert.ok(!missing.display.message.includes(resources));
 await fs.writeFile(path.join(resources,'refshelf.exe'),'disposable placeholder');
 const failed=await checkedExit(launch(true));
 assert.equal(failed.windows,1);assert.equal(failed.display.title,'RefShelf');assert.ok(!failed.display.message.includes('must-not-expose'));
});

test('last-library profile restores once, checks identity, and returns to a safe chooser',async t=>{
 const s=await session(t),profile=path.join(s.dir,'profile'),first=path.join(s.dir,'First library'),second=path.join(s.dir,'Second library');
 await fs.mkdir(first);await fs.mkdir(second);
 const identities=new Map([[first,'library-one'],[second,'library-two']]);
 const vm=require('node:vm'),{EventEmitter}=require('node:events'),{createRequire}=require('node:module');
 const mainPath=path.join(__dirname,'index.cjs'),requireMain=createRequire(mainPath);
 const source=await fs.readFile(mainPath,'utf8'),child=requireMain('./child.cjs');
 const initializations=[];
 async function launch(picks=[]){
  const handlers=new Map(),connections=[],choices=[];
  let win;
  const app=Object.assign(new EventEmitter(),{isPackaged:false,setAppUserModelId(){},commandLine:{hasSwitch:()=>true,getSwitchValue:()=>profile},setPath:(key,value)=>{assert.equal(key,'userData');assert.equal(value,profile);},getPath:key=>{assert.equal(key,'userData');return profile;},
   whenReady:()=>Promise.resolve(),quit(){}});
  class BrowserWindow extends EventEmitter{
   constructor(){super();win=this;this.gone=false;this.webContents=Object.assign(new EventEmitter(),{
    mainFrame:{url:'refshelf://app/index.html'},isDestroyed:()=>this.gone,setWindowOpenHandler(){},send(){},
   });}
   removeMenu(){} isDestroyed(){return this.gone;} loadURL(){}
  }
  class FixtureCore{
   constructor(_exe,folder){this.folder=folder;this.closed=false;this.pending=new Map();connections.push(this);}
   async request(method){
    if(this.closed)throw new child.CoreError('core_disconnected','synthetic close');
    if(method==='protocol.info')return {version:1};
    const library_id=identities.get(this.folder);
    if(!library_id)throw new child.CoreError('library_not_found','private folder path '+this.folder);
    if(method==='library.info')return {library_id,catalog_revision:1};
    return {path:path.join(this.folder,'sample.png'),media_type:'image'};
   }
   stop(){this.closed=true;}
  }
  const electron={app,BrowserWindow,dialog:{showOpenDialog:async(_w,opt)=>{
   choices.push(opt.properties);assert.ok(picks.length,'unexpected picker');
   const chosen=picks.shift();return chosen?{canceled:false,filePaths:[chosen]}:{canceled:true,filePaths:[]};
  }},protocol:{registerSchemesAsPrivileged(){},handle(){}},ipcMain:{handle:(ch,fn)=>handlers.set(ch,fn),on(){}},
   session:{defaultSession:{setPermissionRequestHandler(){},setPermissionCheckHandler(){},on(){}}}};
  const nativeExec={execFile:(_exe,args,_opts,cb)=>{
   initializations.push(args);assert.equal(args[0],'library');assert.equal(args[1],'init');
   identities.set(args[2],'library-created');cb(null,'{}','');
  }};
  vm.runInNewContext(source,{require:(id)=>id==='electron'?electron:id==='node:child_process'?nativeExec:id==='./child.cjs'?{...child,Core:FixtureCore}:requireMain(id),
   __dirname,Buffer,URL,Response,process,setTimeout,clearTimeout,clearInterval,setInterval:()=>({unref(){}})});
  await new Promise(resolve=>setImmediate(resolve));
  return {connections,choices,close(){win.gone=true;win.emit('closed');},ipc:(channel,...args)=>handlers.get(channel)({sender:win.webContents,senderFrame:win.webContents.mainFrame},...args)};
 }
 const firstApp=await launch([first]);
 assert.equal((await firstApp.ipc('rs:restore-library',{path:second})).ok,false);
 assert.equal((await firstApp.ipc('rs:restore-library')).value,null);
 assert.equal(firstApp.choices.length,0);
 assert.equal((await firstApp.ipc('rs:library',{mode:'open'})).value.id,'library-one');
 firstApp.close();

 const restarted=await launch([null,second]);
 assert.equal((await restarted.ipc('rs:restore-library')).value.id,'library-one');
 assert.equal(restarted.choices.length,0);
 const before=restarted.connections[0];
 assert.equal((await restarted.ipc('rs:leave-library')).value.canReturn,true);
 assert.equal(before.closed,true);assert.equal(restarted.choices.length,0);
 assert.equal((await restarted.ipc('rs:restore-library')).value,null,'automatic restore cannot rerun after explicit leave');
 assert.equal((await restarted.ipc('rs:library',{mode:'open'})).value,null);
 assert.equal((await restarted.ipc('rs:library',{mode:'reopen'})).value.id,'library-one');
 assert.equal(restarted.choices.length,1);
 assert.equal((await restarted.ipc('rs:leave-library')).ok,true);
 assert.equal((await restarted.ipc('rs:library',{mode:'new'})).value.id,'library-created');
 assert.deepEqual(initializations.map(a=>[...a]),[['library','init',second,'--json']]);
 restarted.close();

 identities.delete(second);
 const missing=await launch();
 assert.equal((await missing.ipc('rs:restore-library')).value,null);
 assert.equal(missing.connections[0].closed,true);assert.equal(missing.choices.length,0);
 missing.close();

 identities.set(second,'replacement');
 const replaced=await launch([second]);
 assert.equal((await replaced.ipc('rs:restore-library')).value,null);
 assert.equal(replaced.connections[0].closed,true);assert.equal(replaced.choices.length,0);
 assert.equal((await replaced.ipc('rs:library',{mode:'open'})).value.id,'replacement','explicit picker may approve new library identity');
 assert.equal(replaced.choices.length,1);
 assert.equal(initializations.length,1,'restore never auto-creates or writes to library');
 replaced.close();
});

test('core import progress only accepts the current request and sends no source details',async t=>{
 const s=await session(t),normal=s.open('reader',()=>{}),updates=[];
 const opts={importTotal:2,importProgress:progress=>updates.push(progress)};
 const result=await normal.request('item.import',{sources:[{},{}],progress:true},opts);
 assert.deepEqual(result,{added:1});
 await normal.request('inspect'); // Late frame has reached the same read loop.
 assert.deepEqual(updates,[
  {phase:'starting',file_index:0,total_files:2,completed_files:0},
  {phase:'copying',file_index:0,total_files:2,completed_files:0,bytes_done:1,bytes_total:8},
 ]);
 assert.equal(normal.pending.size,0);
 const refused=s.open('reader',()=>{});
 assert.deepEqual(await refused.request('item.import',{sources:[{},{}]}),{added:1});
 const died=s.open('progress-loss',()=>{}),partial=[];
 await died.request('protocol.info');died.ready=true;
 await assert.rejects(died.request('item.import',{sources:[{},{}],progress:true},{importTotal:2,importProgress:p=>partial.push(p)}),e=>e.code==='core_disconnected');
 assert.ok(partial.length>0&&partial.every(p=>p.phase!=='finished'));
 assert.equal(died.pending.size,0);
});

test('core source progress is monotonic, request-bound and strips paths',async t=>{
 const s=await session(t),progress=[];
 const client=s.open('reader',()=>assert.fail('valid source progress is nonterminal'));
 await client.request('protocol.info');client.ready=true;
 const result=await client.request('source.scan',{progress:true},{sourceProgress:data=>progress.push(data)});
 assert.deepEqual(result,{scanned:2,failures:[]});
 await client.request('inspect');
 assert.deepEqual(progress,[
  {phase:'discovering',attempted:0},
  {phase:'indexing',attempted:3,source_count:2,source_index:1,source_attempted:3,source_total:7},
  {phase:'discovering',attempted:7,source_count:2,source_index:2},
  {phase:'indexing',attempted:7,source_count:2,source_index:2,source_attempted:0,source_total:0},
 ]);
 await client.request('source.scan',{}, {sourceProgress:data=>progress.push(data)});
 assert.equal(progress.length,4,'progress requires explicit internal subscription');
});
