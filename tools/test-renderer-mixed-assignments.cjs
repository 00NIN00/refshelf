'use strict';
// Exact built desktop renderer; only synthetic cards and an in-page mock bridge.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const http=require('node:http');
const path=require('node:path');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
const mime={'.html':'text/html','.js':'text/javascript','.css':'text/css'};
const server=http.createServer(async(req,res)=>{
 try{
  if(req.url!=='/'&&!/^\/assets\/[A-Za-z0-9._-]+$/u.test(req.url)){res.writeHead(404).end();return;}
  const file=path.join(out,req.url==='/'?'index.html':req.url.slice(1));
  res.setHeader('content-type',mime[path.extname(file)]||'application/octet-stream');
  res.end(await fs.readFile(file));
 }catch{res.writeHead(404).end();}
});

async function run(){
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const page=await browser.newPage({viewport:{width:1440,height:940}});
  page.setDefaultTimeout(4000);
  await page.addInitScript(()=>{
   let rev=1,change,finish;
   const cards=[
    {id:'first',tags:['mixed-tag','all-tag'],collections:['mixed-collection','all-collection']},
    {id:'second',tags:['all-tag','other-tag'],collections:['all-collection']},
    {id:'unselected',tags:['other-tag'],collections:[]},
   ].map(card=>({...card,name:'Fixture '+card.id,media_type:'png',state:'available',byte_size:123,note:'',favorite:false,
    own_path:'media/'+card.id,fingerprint:'fixture-'+card.id}));
   const tags=[{id:'mixed-tag',name:'Частичный тег'},{id:'all-tag',name:'Общий тег'},{id:'other-tag',name:'Другой тег'}];
   const collections=[{id:'mixed-collection',name:'Частичная коллекция'},{id:'all-collection',name:'Общая коллекция'}];
   const image='data:image/svg+xml,'+encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="72" height="48"><rect width="100%" height="100%" fill="green"/></svg>');
   window.chipFixture={requests:[],cards,complete:()=>finish()};
   window.refshelf={
    async pickLibrary(){return {id:'fixture',catalog_revision:rev};},
    async prepareMediaDrag(){return {token:null,failed:[]};},
    onConnectionLost(){return ()=>{};},
    onCatalogChanged(fn){change=fn;return ()=>{change=null;};},
    async request(method,p={}){
     if(method==='library.info')return {id:'fixture',catalog_revision:rev};
     if(method==='catalog.search')return {total:cards.length,next_page:null,items:cards.map(c=>({...c})),catalog_revision:rev};
     if(method==='tag.list')return tags;
     if(method==='collection.list')return collections;
     if(method==='item.thumbnail')return {url:image,media_type:'image'};
     if(method==='item.assign'){
      window.chipFixture.requests.push({ids:[...p.ids],patch:p.patch});
      await new Promise(resolve=>{finish=resolve;});
      for(const row of cards.filter(c=>p.ids.includes(c.id))){
       if(p.patch.add_tags)row.tags=[...new Set([...row.tags,...p.patch.add_tags])];
       if(p.patch.add_collections)row.collections=[...new Set([...row.collections,...p.patch.add_collections])];
      }
      const updated=++rev;setTimeout(()=>change?.({catalog_revision:updated}),0);
      return {affected:1};
     }
     return [];
    },
   };
  });
  await page.goto('http://127.0.0.1:'+server.address().port);
  await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
  await page.locator('[data-item-id=first]').click();
  await page.locator('[data-item-id=second]').click({modifiers:['Control']});
  assert.equal(await page.locator('.rs-selection').textContent(),'Выбрано: 2');

  const testChip=async(group,name,already,remove,count)=>{
   const section=page.getByRole('region',{name:'Назначенные '+group});
   const chip=section.locator('.rs-assigned-tag').filter({hasText:name});
   const plus=chip.getByRole('button',{name:'Добавить всем: '+name,exact:true});
   const minus=chip.getByRole('button',{name:remove,exact:true});
   await plus.waitFor();await minus.waitFor();
   assert.equal(await section.getByRole('button',{name:'Добавить всем: '+already,exact:true}).count(),0);
   assert.match(await chip.getAttribute('class'),/rs-assigned-mixed/u);
   await plus.focus();
   await page.keyboard.press('Enter');
   await page.keyboard.press('Enter');
   await page.waitForFunction(n=>window.chipFixture.requests.length===n,count);
   assert.match(await chip.getAttribute('class'),/rs-assigned-mixed/u,'wait for committed response');
   await page.evaluate(()=>window.chipFixture.complete());
   await plus.waitFor({state:'detached'});
   await minus.waitFor();
   assert.doesNotMatch(await chip.getAttribute('class'),/rs-assigned-mixed/u);
   assert.equal(await minus.evaluate(el=>document.activeElement===el),true);
  };
  await testChip('теги','Частичный тег','Общий тег','Снять тег Частичный тег',1);
  await testChip('коллекции','Частичная коллекция','Общая коллекция','Снять коллекцию Частичная коллекция',2);
  const state=await page.evaluate(()=>window.chipFixture);
  assert.deepEqual(state.requests,[
   {ids:['first','second'],patch:{add_tags:['mixed-tag']}},
   {ids:['first','second'],patch:{add_collections:['mixed-collection']}},
  ]);
  assert.deepEqual(state.cards.map(({tags,collections})=>({tags,collections})),[
   {tags:['mixed-tag','all-tag'],collections:['mixed-collection','all-collection']},
   {tags:['all-tag','other-tag','mixed-tag'],collections:['all-collection','mixed-collection']},
   {tags:['other-tag'],collections:[]},
  ]);
  console.log('PASS mixed tag and manual collection add-to-all, one scoped assignment each, focus and other memberships preserved');
 }finally{
  await browser?.close();
  await new Promise(resolve=>server.close(resolve));
 }
}
run().catch(error=>{console.error(error);process.exitCode=1;});
