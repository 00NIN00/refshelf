'use strict';
// Exact built desktop renderer in Chromium; only inline and repository demo media.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const http=require('node:http');
const path=require('node:path');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
const video=path.join(__dirname,'../work/assets/flower.mp4');
const mime={'.html':'text/html','.js':'text/javascript','.css':'text/css','.mp4':'video/mp4'};
const server=http.createServer(async(req,res)=>{
 try{
  if(req.url!=='/'&&req.url!=='/fixture-preview.mp4'&&!/^\/assets\/[A-Za-z0-9._-]+$/u.test(req.url)){
   res.writeHead(404).end();return;
  }
  const file=req.url==='/fixture-preview.mp4'?video:path.join(out,req.url==='/'?'index.html':req.url.slice(1));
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
   const image='data:image/svg+xml,'+encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="72" height="48"><rect width="100%" height="100%" fill="green"/></svg>');
   const cards=['image','video'].map(id=>({
    id,name:'Fixture '+id,media_type:id==='image'?'png':'mp4',state:'available',byte_size:123,note:'',favorite:false,tags:[],collections:[],
    own_path:'media/'+id,fingerprint:'fixture-'+id,
   }));
   const fixture={writes:[],releases:[],finishSmart:null,finishImport:null};window.backdropFixture=fixture;
   window.refshelf={
    async pickLibrary(){return {id:'fixture',catalog_revision:1};},
    async pickImportFiles(){return [{handle:'upload',name:'test.gif',previewUrl:null,media_type:'gif'}];},
    async releaseImportFiles(handles){fixture.releases.push(handles);},
    async prepareMediaDrag(){return {token:null,failed:[]};},
    onConnectionLost(){return ()=>{};},
    onCatalogChanged(){return ()=>{};},
    async request(method,p={}){
     if(method==='library.info')return {id:'fixture',catalog_revision:1};
     if(method==='tag.list')return [{id:'tag',name:'Fixture tag'}];
     if(method==='collection.list')return [{id:'collection',name:'Fixture collection'}];
     if(method==='smart.create'){
      fixture.writes.push(method);
      await new Promise(resolve=>{fixture.finishSmart=resolve});
      throw Error('invalid_query: Fixture error');
     }
     if(method==='item.import'){
      fixture.writes.push(method);
      await new Promise(resolve=>{fixture.finishImport=resolve});
      return {added:[],promoted:[],duplicate:[],failed:[{index:0,message:'Fixture import error'}]};
     }
     if(method==='catalog.search')return {total:cards.length,next_page:null,items:cards,catalog_revision:1};
     if(method==='item.thumbnail')return {url:image,media_type:'image'};
     if(method==='item.preview')return p.id==='video'?{url:'/fixture-preview.mp4',media_type:'video'}:{url:image,media_type:'image'};
     return [];
    },
   };
  });
  await page.goto('http://127.0.0.1:'+server.address().port);
  await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
  const dialog=page.locator('dialog.preview-dialog[open]'),photo=page.locator('[data-item-id=image]'),movie=page.locator('[data-item-id=video]');
  const open=async card=>{await card.focus();await page.keyboard.press('Space');await dialog.waitFor();};
  const outside=async()=>{
   const r=await dialog.boundingBox();
   assert.ok(r&&r.x>20,'fixture viewport has room outside the dialog');
   return {x:r.x-15,y:r.y+r.height/2};
  };
  const stillOpen=async message=>assert.equal(await dialog.count(),1,message);
  await open(photo);
  const image=dialog.locator('.large-media img');
  await image.click();await stillOpen('clicking the image must not close');
  const box=await image.boundingBox(),edge=await outside();
  assert.ok(box);
  await page.mouse.move(box.x+box.width/2,box.y+box.height/2);
  await page.mouse.down();await page.mouse.move(edge.x,edge.y,{steps:10});await page.mouse.up();
  await stillOpen('pressing inside and releasing outside must not close');
  await page.mouse.click(edge.x,edge.y,{button:'right'});
  await stillOpen('secondary backdrop click must not close');
  await page.mouse.click(edge.x,edge.y);
  await dialog.waitFor({state:'detached'});
  await page.waitForFunction(()=>document.activeElement?.dataset.itemId==='image');

  await open(photo);
  await dialog.getByRole('button',{name:'Следующий →',exact:true}).click();
  const player=dialog.locator('video[controls]');
  await player.waitFor();
  await page.waitForFunction(()=>document.querySelector('dialog video')?.readyState>=1);
  const v=await player.boundingBox();assert.ok(v);
  await page.mouse.click(v.x+v.width/2,v.y+v.height-13);
  await stillOpen('using the video control bar must not close');
  await page.keyboard.press('Escape');
  await dialog.waitFor({state:'detached'});

  await open(movie);
  await player.waitFor();
  const movieEdge=await outside();
  await page.mouse.click(movieEdge.x,movieEdge.y);
  await dialog.waitFor({state:'detached'});
  await page.waitForFunction(()=>document.activeElement?.dataset.itemId==='video');
  console.log('PASS preview backdrop, image click, inside-to-outside drag, video controls, Escape, and restored focus');

  const modal=page.locator('dialog[open]');
  const button=(name,root=page)=>root.getByRole('button',{name,exact:true});
  const reopen=async(name)=>{await button(name).click();await modal.waitFor();};
  const outsideClick=async()=>{
   const r=await modal.boundingBox();assert.ok(r&&r.x>20);
   await page.mouse.click(r.x-15,r.y+r.height/2);
  };
  const waitClosed=()=>modal.waitFor({state:'detached'});
  const pressEscape=async()=>{await page.keyboard.press('Escape');await waitClosed();};
  const smart='Сохранить поиск как умную коллекцию';
  const search=page.getByRole('combobox',{name:'Поиск по имени, заметке и тегам'});
  await search.fill('Fixture');
  await reopen(smart);
  await modal.getByRole('textbox',{name:'Название'}).fill('Unsaved name');
  await outsideClick();await waitClosed();
  assert.equal(await search.inputValue(),'Fixture');
  assert.deepEqual(await page.evaluate(()=>window.backdropFixture.writes),[]);
  await reopen('Создать коллекцию');await outsideClick();await waitClosed();
  await reopen('Управление тегами');await outsideClick();await waitClosed();
  await reopen('Управление тегами');await button('Создать тег',modal).click();
  await modal.getByRole('heading',{name:'Создать тег'}).waitFor();
  await outsideClick();await waitClosed();

  await reopen(smart);
  await modal.getByRole('textbox',{name:'Название'}).fill('Rejected');
  await button('Сохранить',modal).click();
  await page.waitForFunction(()=>window.backdropFixture.finishSmart);
  await outsideClick();await modal.waitFor();
  await page.evaluate(()=>window.backdropFixture.finishSmart());
  await modal.getByRole('alert').getByText('Fixture error').waitFor();
  await outsideClick();await modal.getByRole('alert').getByText('Fixture error').waitFor();
  await button('Закрыть сообщение',modal).click();
  await outsideClick();await waitClosed();

  await reopen('Управление тегами');
  await button('Удалить Fixture tag',modal).click();
  await modal.getByRole('heading',{name:'Удалить «Fixture tag»?'}).waitFor();
  await outsideClick();await modal.getByRole('heading',{name:'Удалить «Fixture tag»?'}).waitFor();
  await pressEscape();

  await photo.click({button:'right'});
  await button('В системную корзину').click();
  await modal.getByRole('heading',{name:'В системную корзину'}).waitFor();
  await outsideClick();await modal.getByRole('heading',{name:'В системную корзину'}).waitFor();
  await pressEscape();

  await button('Fixture collection').click();
  await reopen('Добавить файлы');
  await modal.getByText('Fixture image',{exact:true}).waitFor();
  const pick=modal.getByRole('checkbox').first();
  await pick.check();
  await outsideClick();assert.equal(await pick.isChecked(),true);
  await pick.uncheck();await outsideClick();await waitClosed();

  await reopen('＋ Импорт');
  await modal.getByRole('textbox',{name:'Название файла'}).fill('Draft import name');
  await outsideClick();
  assert.equal(await modal.getByRole('textbox',{name:'Название файла'}).inputValue(),'Draft import name');
  await button('Добавить',modal).click();
  await page.waitForFunction(()=>window.backdropFixture.finishImport);
  await outsideClick();await modal.waitFor();
  await page.evaluate(()=>window.backdropFixture.finishImport());
  await modal.getByText('test.gif: Fixture import error',{exact:true}).waitFor();
  await outsideClick();await modal.getByText('test.gif: Fixture import error',{exact:true}).waitFor();
  assert.deepEqual(await page.evaluate(()=>window.backdropFixture.releases),[]);
  await pressEscape();
  assert.deepEqual(await page.evaluate(()=>window.backdropFixture.releases),[['upload']]);

  const view=button('Вид сетки');
  await view.click();
  const slider=page.getByRole('slider',{name:'Размер карточек'});
  await slider.click();await slider.waitFor();
  await page.mouse.click(15,400);await slider.waitFor({state:'hidden'});
  console.log('PASS ordinary dialogs and anchored menu dismiss; errors, selection, confirmations and import stay');
 }finally{
  await browser?.close();
  await new Promise(resolve=>server.close(resolve));
 }
}
run().catch(error=>{console.error(error);process.exitCode=1;});
