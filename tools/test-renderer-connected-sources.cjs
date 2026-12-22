'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const http=require('node:http');
const path=require('node:path');
const {chromium}=require('playwright');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
const mime={'.html':'text/html','.js':'text/javascript','.css':'text/css'};
const server=http.createServer(async(req,res)=>{
 try{
  if(req.url!=='/'&&!/^\/assets\/[A-Za-z0-9._-]+$/u.test(req.url)){res.writeHead(404).end();return;}
  const file=path.join(out,req.url==='/'?'index.html':req.url.slice(1));
  res.setHeader('content-type',mime[path.extname(file)]||'application/octet-stream');
  res.end(await fs.readFile(file));
 }catch{res.writeHead(404).end()}
});
async function run(){
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const page=await browser.newPage({viewport:{width:980,height:700}});
  page.setDefaultTimeout(4000);
  await page.addInitScript(()=>{
   const root='Z:/RefShelf-GUI-fixture';
   const source=(id,path,availability='unverified')=>({id,path,enabled:true,generation:1,availability});
   const fixture={ops:[],items:[source('online',root+'/Online','online'),source('offline',root+'/Offline','root_offline')],listener:null,cancelPick:false,cancelDisconnect:true};
   fixture.emitAt=(at,data)=>{
    Object.defineProperty(performance,'now',{configurable:true,value:()=>at});
    try{fixture.listener?.(data)}finally{delete performance.now}
   };
   window.sourcesFixture=fixture;
   window.refshelf={
    async pickLibrary(){return {id:'fixture',catalog_revision:1}},
    async request(method){return method==='catalog.search'?{total:0,items:[],next_page:null,catalog_revision:1}:[]},
    onCatalogChanged(){return ()=>{}},
    onConnectionLost(){return ()=>{}},
    onSourceProgress(cb){fixture.listener=cb;return ()=>{fixture.listener=null}},
    async listSources(){return fixture.items.slice()},
    async connectSource(){
     fixture.ops.push(['picker']);
     if(fixture.cancelPick)return null;
     const item=source('new',root+'/New');fixture.items.push(item);return item;
    },
    async scanSources(arg){
     fixture.ops.push(['scan',arg?.id??'all']);
     return new Promise((resolve,reject)=>{
      fixture.finish=()=>{
       if(arg?.id==='new'){fixture.items.find(i=>i.id==='new').availability='online';resolve({scanned:3,added:3,updated:0,failures:[],warnings:[]});return;}
       if(arg?.id==='offline'){reject(Error('busy: test'));return;}
       resolve({scanned:7,added:0,updated:3,failures:[{source_id:'offline',path:root+'/Offline',code:'root_offline',message:'Fixture disk removed'}],warnings:[{source_id:'online',path:root+'/Online/skipped.mp4',code:'warning',message:'Fixture file skipped'}]});
      };
     });
    },
    async disconnectSource({id}){
     fixture.ops.push(['disconnect',id]);
     if(fixture.cancelDisconnect)return {cancelled:true};
     fixture.items=fixture.items.filter(i=>i.id!==id);return {cancelled:false};
    },
   };
  });
  await page.goto('http://127.0.0.1:'+server.address().port);
  await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
  const opener=page.getByRole('button',{name:'Подключённые папки',exact:true});
  const modal=page.getByRole('dialog',{name:'Подключённые папки',exact:true});
  const add=modal.getByRole('button',{name:'Подключить папку',exact:true});
  const all=modal.getByRole('button',{name:'Обновить все',exact:true});
  const close=modal.getByRole('button',{name:'Закрыть',exact:true});
  const row=part=>modal.getByRole('listitem').filter({hasText:part});
  const outside=async()=>{
   const r=await modal.boundingBox();assert.ok(r&&r.x>8);
   await page.mouse.click(r.x-5,r.y+r.height/2);
  };
  await opener.click();
  await row('/Offline').getByText('Диск или папка недоступны', {exact:true}).waitFor();
  await outside();
  await modal.waitFor({state:'hidden'});
  await page.waitForFunction(()=>document.activeElement?.textContent?.trim()==='Подключённые папки');
  await opener.click();
  await page.evaluate(()=>{window.sourcesFixture.cancelPick=true});
  await add.click();
  await page.waitForFunction(()=>window.sourcesFixture.ops.length===1);
  assert.deepEqual(await page.evaluate(()=>window.sourcesFixture.ops),[['picker']]);
  await page.evaluate(()=>{window.sourcesFixture.cancelPick=false});
  await add.click();
  await row('/New').getByText('Ещё не проверялась', {exact:true}).waitFor();
  await modal.getByText('Ищем файлы…',{exact:true}).waitFor();
  const eta=modal.locator('.rs-progress-eta');
  await eta.getByText('Оцениваем время…',{exact:true}).waitFor();
  assert.ok(await add.isDisabled());assert.ok(await all.isDisabled());assert.ok(await close.isDisabled());
  await page.keyboard.press('Escape');
  await outside();
  assert.equal(await modal.count(),1,'scan should not dismiss via backdrop or Escape');
  await page.evaluate(()=>window.sourcesFixture.listener({phase:'discovering',attempted:0,source_count:1,source_index:1}));
  assert.equal(await modal.locator('progress[value]').count(),0,'discovery has no known denominator');
  await page.evaluate(()=>window.sourcesFixture.listener({phase:'indexing',attempted:2,source_count:1,source_index:1,source_attempted:2,source_total:3}));
  const determinate=modal.locator('progress[value="2"][max="3"]');
  await determinate.waitFor({timeout:1800});
  assert.ok((await determinate.boundingBox()).height>=10,'visible progress track');
  await modal.getByText('В этой папке: 2 / 3',{exact:true}).waitFor();
  await modal.getByText('Проверено кандидатов: 2',{exact:true}).waitFor();
  assert.equal(await modal.locator('progress[value]').count(),1,'known per-folder denominator is reported');
  await page.evaluate(()=>window.sourcesFixture.finish());
  await row('/New').getByText('Доступна',{exact:true}).waitFor();
  await modal.getByText(/Просмотрено: 3/).waitFor();
  assert.deepEqual(await page.evaluate(()=>window.sourcesFixture.ops),[['picker'],['picker'],['scan','new']]);
  await all.click();
  await page.waitForFunction(()=>window.sourcesFixture.ops.at(-1)?.[1]==='all');
  await page.evaluate(()=>{
   const meta={phase:'indexing',source_count:2,source_index:1,source_total:100};
   [[0,0],[500,25],[1000,50]].forEach(([at,n])=>window.sourcesFixture.emitAt(at,{...meta,attempted:n,source_attempted:n}));
  });
  await eta.getByText('До конца проверки папки: ≈ 5 с',{exact:true}).waitFor();
  await modal.getByText('Папка 1 из 2',{exact:true}).waitFor();
  await modal.locator('progress[value="50"][max="100"]').waitFor();
  await page.evaluate(()=>window.sourcesFixture.listener({phase:'discovering',attempted:100,source_count:2,source_index:2}));
  await modal.getByText('Папка 2 из 2',{exact:true}).waitFor();
  assert.equal(await modal.locator('progress[value]').count(),0,'changing folders becomes indeterminate');
  await eta.getByText('Оцениваем время…',{exact:true}).waitFor();
  await page.evaluate(()=>window.sourcesFixture.listener({phase:'indexing',attempted:100,source_count:2,source_index:2,source_attempted:0,source_total:0}));
  await modal.getByText('В этой папке нет файлов для проверки.',{exact:true}).waitFor();
  assert.equal(await modal.locator('progress').count(),0,'an empty folder has no percentage');
  assert.equal(await eta.textContent(),'','empty folder does not show stale ETA');
  await page.evaluate(()=>window.sourcesFixture.finish());
  await modal.getByText('Fixture file skipped',{exact:true}).waitFor();
  await modal.getByText('Fixture disk removed',{exact:true}).waitFor();
  await outside();await page.keyboard.press('Escape');
  assert.equal(await modal.count(),1,'partial results need explicit dismissal');
  assert.ok(await close.isEnabled());await close.click();await modal.waitFor({state:'hidden'});
  await opener.click();
  await row('/Offline').getByRole('button',{name:'Обновить',exact:true}).click();
  await page.waitForFunction(()=>window.sourcesFixture.ops.at(-1)?.[1]==='offline');
  await page.evaluate(()=>window.sourcesFixture.finish());
  await modal.getByRole('alert').getByText(/Библиотека занята/).waitFor();
  assert.equal(await eta.textContent(),'','error does not retain ETA');
  await modal.getByRole('button',{name:'Скрыть результаты',exact:true}).click();
  await row('/Online').getByRole('button',{name:'Отключить',exact:true}).click();
  await page.waitForFunction(()=>window.sourcesFixture.ops.at(-1)?.[0]==='disconnect');
  await row('/Online').waitFor();
  await page.evaluate(()=>{window.sourcesFixture.cancelDisconnect=false});
  await row('/Online').getByRole('button',{name:'Отключить',exact:true}).click();
  await row('/Online').waitFor({state:'hidden'});
  await modal.getByText('Папка отключена. Файлы остались на диске.',{exact:true}).waitFor();
  console.log('PASS connected folders: idle dismissal/focus, canceled picker, initial/one/all scan, honest progress, partial and fatal errors, canceled then confirmed disconnect');
 }finally{
  await browser?.close();
  await new Promise(resolve=>server.close(resolve));
 }
}
run().catch(error=>{console.error(error);process.exitCode=1;});
