'use strict';
// Browser regression with generated bridge responses; never opens a real library.
const {chromium}=require('playwright');
const http=require('node:http');
const fs=require('node:fs/promises');
const path=require('node:path');
const assert=require('node:assert/strict');

(async()=>{
 const out=path.resolve(process.argv[2]||'apps/desktop/dist');
 const server=http.createServer(async(req,res)=>{
  try{
   const file=path.join(out,req.url==='/'?'index.html':req.url);
   res.setHeader('content-type',{'.html':'text/html','.js':'text/javascript','.css':'text/css'}[path.extname(file)]||'application/octet-stream');
   res.end(await fs.readFile(file));
  }catch{res.writeHead(404).end()}
 });
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const page=await browser.newPage({viewport:{width:1440,height:940}});
  page.setDefaultTimeout(2800);
  await page.addInitScript(()=>{
   const card={id:'duplicate',name:'Existing card',media_type:'gif',state:'available',byte_size:1,note:'',favorite:false,tags:[],collections:[]};
   const image='data:image/svg+xml,'+encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="146" height="80"><rect width="100%" height="100%" fill="red"/></svg>');
   const state={picks:0,imports:[],releases:[],grants:[]};window.fixture=state;
   window.refshelf={
    onCatalogChanged(){return()=>{}},onConnectionLost(){return()=>{}},
    async pickLibrary(){return {id:'fixture',catalog_revision:1}},
    async pickImportFiles(){
     const n=++state.picks;
     const rows=[{handle:'duplicate-'+n,name:'duplicate.gif',media_type:'gif',previewUrl:null},
                 {handle:'failed-'+n,name:'broken.mp4',media_type:'video',previewUrl:null}];
     state.grants.push(...rows.map(row=>row.handle));return rows;
    },
    async releaseImportFiles(handles){state.releases.push(handles);state.grants=state.grants.filter(h=>!handles.includes(h))},
    async request(method,p={}){
     if(method==='library.info')return {id:'fixture',catalog_revision:1};
     if(method==='catalog.search')return {items:[card],total:1,catalog_revision:1,next_page:null,previous_page:null};
     if(method==='tag.list')return [{id:'tag',name:'Fixture tag'}];
     if(method==='collection.list')return [{id:'collection',name:'Fixture collection'}];
     if(method==='item.info')return card;
     if(method==='item.thumbnail'||method==='item.preview')return {url:image,media_type:'gif'};
     if(method==='item.import'){
      state.imports.push(p);
      const n=state.picks;
      if(p.sources.some(s=>!state.grants.includes(s.handle)))throw Error('Release invalidated retry');
      if(p.sources.length===2){
       state.grants=state.grants.filter(h=>h!=='duplicate-'+n);
       return {added:[],promoted:[],duplicate:[{id:card.id,index:0}],failed:[{handle:'failed-'+n,index:1,message:'Fixture validation error'}]};
      }
      state.grants=state.grants.filter(h=>h!=='failed-'+n);
      return {added:[{id:'recovered',index:0}],promoted:[],duplicate:[],failed:[]};
     }
     return [];
    }
   };
  });
  const button=(name,root=page)=>root.getByRole('button',{name,exact:true});
  const report=page.locator('dialog.import-review');
  const data=()=>page.evaluate(()=>window.fixture);
  await page.goto('http://127.0.0.1:'+server.address().port);
  await button('Открыть библиотеку').click();
  async function begin({drafts=false}={}){
   await button('＋ Импорт').click();
   await report.getByText('broken.mp4',{exact:true}).waitFor();
   if(drafts){
    await report.getByRole('combobox',{name:'Теги'}).fill('Fixture tag');
    await report.getByRole('option',{name:'Fixture tag',exact:true}).click();
    await report.getByLabel('Коллекция',{exact:true}).selectOption('collection');
    await report.getByLabel(/Полная проверка видео/).check();
   }
   await button('Добавить',report).click();
   await report.getByText('broken.mp4: Fixture validation error',{exact:true}).waitFor();
  }
  async function browse(){
   await button('К карточке',report).click();
   await report.waitFor({state:'hidden'});
   await page.locator('.inspector').getByRole('heading',{name:'Existing card'}).waitFor();
  }
  async function resume(){
   await button('К результатам импорта').click();
   await report.getByText('duplicate.gif: файл уже есть',{exact:true}).waitFor();
   await report.getByText('broken.mp4: Fixture validation error',{exact:true}).waitFor();
  }
  await begin({drafts:true});
  await browse();
  await button('Открыть предпросмотр').click();
  const preview=page.locator('dialog.preview-dialog');
  await preview.waitFor();
  await page.keyboard.press('Escape');
  await preview.waitFor({state:'hidden'});
  await resume();
  assert.deepEqual((await data()).releases,[]);
  assert.equal((await data()).imports.length,1);
  assert.equal((await data()).picks,1);
  await button('Повторить неудачные',report).click();
  await report.getByText(/Добавлено: 1.*Дубли: 1.*Ошибки: 0/).waitFor();
  assert.deepEqual((await data()).imports[1],{
   sources:[{handle:'failed-1'}],tags:['tag'],collections:['collection'],video_validation:'full'
  });
  await page.keyboard.press('Escape');
  await report.waitFor({state:'hidden'});
  await begin();
  await browse();
  await resume();
  await page.keyboard.press('Escape');
  await report.waitFor({state:'hidden'});
  assert.equal(await button('К результатам импорта').count(),0);
  assert.deepEqual((await data()).grants,[]);
  assert.deepEqual((await data()).releases,[['duplicate-1','failed-1'],['duplicate-2','failed-2']]);
  assert.equal((await data()).imports.length,3); // canceled report did not retry.
  console.log('PASS suspended import report: browse, resume, retry only failed, discard releases');
 }finally{await browser?.close();await new Promise(resolve=>server.close(resolve))}
})().catch(err=>{console.error(err);process.exitCode=1});
