'use strict';
// Fresh headless browser, mocked local IPC, two generated images. No desktop or personal data.
const {chromium}=require('playwright'),fs=require('node:fs/promises'),http=require('node:http'),path=require('node:path'),assert=require('node:assert/strict');
(async()=>{
 const dist=path.resolve(process.argv[2]||'apps/desktop/dist');
 const server=http.createServer(async(req,res)=>{try{
  const url=new URL(req.url,'http://localhost'),file=path.resolve(dist,'.'+(url.pathname==='/'?'/index.html':url.pathname));
  if(!file.startsWith(dist+path.sep))throw Error('invalid path');
  res.setHeader('content-type',({'.html':'text/html','.js':'text/javascript','.css':'text/css'})[path.extname(file)]||'application/octet-stream');
  res.end(await fs.readFile(file));
 }catch{res.writeHead(404).end()}});
 await new Promise(r=>server.listen(0,'127.0.0.1',r));let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});const page=await browser.newPage({viewport:{width:1440,height:940}});
  await page.addInitScript(()=>{
   const c=[{id:'one',name:'Альбом'},{id:'two',name:'Папка'}],items=['a','b'].map((id,i)=>({id,name:'Card '+id,media_type:'png',state:'available',byte_size:123,note:i?'вторая':'первая',favorite:false,tags:[],collections:i?[]:['one']}));
   const writes=[];window.historyFixture=writes;let rev=1;
   window.refshelf={onConnectionLost:()=>()=>{},onCatalogChanged:()=>()=>{},pickLibrary:async()=>({id:'fixture',catalog_revision:rev}),prepareMediaDrag:async()=>({token:'fixture',failed:[]}),request:async(m,p={})=>{
    if(m==='library.info')return {id:'fixture',catalog_revision:rev};
    if(m==='catalog.search'||m==='catalog.selection')return {items:structuredClone(items),total:2,catalog_revision:rev,next_page:null};
    if(m==='collection.list')return structuredClone(c);
    if(m==='collection.create'){const row={id:'new',name:p.name};c.push(row);return {...row}}
    if(m==='item.info')return structuredClone(items.find(x=>x.id===p.id));
    if(m==='item.thumbnail'){const size=p.id==='a'?[212,507]:[608,112];return {media_type:'image',url:'data:image/svg+xml,'+encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="'+size[0]+'" height="'+size[1]+'"><rect width="100%" height="100%" fill="green"/></svg>')}}
    if(m==='item.assign'){for(const i of items.filter(x=>p.ids.includes(x.id)))i.collections=[...new Set([...i.collections,...(p.patch.add_collections||[])])].filter(x=>!p.patch.remove_collections?.includes(x));rev++;return {affected:1}}
    if(m==='item.edit'){writes.push({...p});const i=items.find(x=>x.id===p.id);i.note=p.note;rev++;return structuredClone(i)}
    return [];
   }};
  });
  const errors=[];page.on('pageerror',e=>errors.push(String(e)));await page.goto('http://127.0.0.1:'+server.address().port);
  await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
  const card=id=>page.locator('[data-item-id="'+id+'"]'),note=page.locator('#rs-file-note'),coll=page.locator('#rs-assignment-collections');
  async function checkGeometry(){
   await page.waitForFunction(()=>document.querySelector('.rs-preview-button img')?.naturalWidth>0);
   const fit=await page.evaluate(()=>{const panel=document.querySelector('.inspector'),box=panel.querySelector('.rs-preview-button'),img=box.querySelector('img'),r=box.getBoundingClientRect(),p=panel.getBoundingClientRect(),im=img.getBoundingClientRect(),css=getComputedStyle(img);
    return {over:panel.scrollWidth-panel.clientWidth,center:Math.abs(r.left+r.width/2-(p.left+panel.clientWidth/2)),fit:css.objectFit,pos:css.objectPosition,dx:Math.abs(im.left+im.width/2-r.left-r.width/2),dy:Math.abs(im.top+im.height/2-r.top-r.height/2),bounds:im.right<=r.right+1&&im.bottom<=r.bottom+1}});
   assert(fit.over<=1&&fit.center<3&&fit.dx<=1&&fit.dy<=1&&fit.bounds&&fit.fit==='contain'&&fit.pos==='50% 50%',JSON.stringify(fit));
  }
  await card('a').click();await checkGeometry();assert.match(await coll.innerText(),/Альбом/);assert.doesNotMatch(await coll.innerText(),/Папка/);
  await note.fill('сохранить позже');await card('b').click();await checkGeometry();assert.equal(await note.inputValue(),'вторая');assert.equal(await page.evaluate(()=>historyFixture.length),0);
  await card('a').click();assert.equal(await note.inputValue(),'сохранить позже');await note.press('Control+Enter');await page.waitForFunction(()=>historyFixture.length===1);assert.deepEqual(await page.evaluate(()=>historyFixture[0]),{id:'a',note:'сохранить позже'});
  await card('b').click({modifiers:['Control']});await coll.getByTitle('Есть у части выделенных').waitFor();
  await coll.getByRole('button',{name:'Добавить коллекцию'}).click();let input=coll.getByRole('combobox');await input.fill('Альбом');await input.press('ArrowDown');await input.press('Enter');
  await page.waitForFunction(()=>!document.querySelector('#rs-assignment-collections .rs-assigned-mixed'));assert.match(await coll.innerText(),/Альбом/);
  await coll.getByRole('button',{name:'Добавить коллекцию'}).click();input=coll.getByRole('combobox');await input.fill('Новая');await input.press('Tab');await page.keyboard.press('Enter');await coll.getByRole('button',{name:'Снять коллекцию Новая'}).click();
  await page.waitForFunction(()=>!document.querySelector('#rs-assignment-collections')?.innerText.includes('Новая'));
  await page.setViewportSize({width:980,height:700});await checkGeometry();assert.deepEqual(errors,[]);console.log('PASS inspector contain/center/no overflow; mixed existing/create/remove collections; inline draft routing + one write');
 }finally{await browser?.close();await new Promise(r=>server.close(r))}
})().catch(e=>{console.error(e);process.exitCode=1});
