'use strict';
// Exact built UI in Edge; only synthetic rules and catalog.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const http=require('node:http');
const path=require('node:path');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
const server=http.createServer(async(req,res)=>{
 try{
  if(req.url!=='/'&&!/^\/assets\/[A-Za-z0-9._-]+$/u.test(req.url)){res.writeHead(404).end();return}
  const file=path.join(out,req.url==='/'?'index.html':req.url.slice(1));
  res.setHeader('content-type',{'.html':'text/html','.js':'text/javascript','.css':'text/css'}[path.extname(file)]||'application/octet-stream');
  res.end(await fs.readFile(file));
 }catch{res.writeHead(404).end()}
});
(async()=>{
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const page=await browser.newPage({viewport:{width:1200,height:800}});
  page.setDefaultTimeout(4500);
  await page.addInitScript(()=>{
   let rev=1,listener;
   const blank={version:1,text:'',include:[],exclude:[],match:'AND',types:[],favorite:false,untagged:false,collection:null};
   const rules=[{id:'legacy',name:'Старое правило',query:{...blank,include:['a'],exclude:['b'],match:'OR'}}];
   const state={writes:[],counts:[],fail:false};window.smartFixture=state;
   window.refshelf={
    async pickLibrary(){return {id:'fixture',catalog_revision:rev}},
    onConnectionLost(){return ()=>{}},
    onCatalogChanged(fn){listener=fn;return ()=>{}},
    async request(method,p={}){
     if(method==='library.info')return {id:'fixture',catalog_revision:rev};
     if(method==='tag.list')return [{id:'a',name:'Школа'},{id:'b',name:'Архив'},{id:'c',name:'Рисунок'}];
     if(method==='collection.list')return [{id:'manual',name:'Моя папка'}];
     if(method==='smart.list')return structuredClone(rules);
     if(method==='catalog.search'){
      const q=p.query;
      if(p.page?.limit===1)state.counts.push(structuredClone(q));
      const total=q.tag_logic==='signed'&&q.match==='OR'&&q.include.includes('a')&&q.exclude.includes('b')?3:q.exclude.includes('b')?1:4;
      return {total,items:[],next_page:null,catalog_revision:rev};
     }
     if(method==='smart.create'||method==='smart.update'){
      state.writes.push({method,...structuredClone(p)});
      if(state.fail)throw Error('invalid_query: Проверочный отказ');
      const saved={id:p.id||'new'+rules.length,name:p.name,query:structuredClone(p.query)};
      const i=rules.findIndex(r=>r.id===saved.id);if(i<0)rules.push(saved);else rules[i]=saved;
      listener?.({catalog_revision:++rev});
      return structuredClone(saved);
     }
     return [];
    },
   };
  });
  await page.goto('http://127.0.0.1:'+server.address().port);
  await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
  const dialog=page.getByRole('dialog',{name:/умную коллекцию|правило умной коллекции/i});
  const smartNav=page.getByRole('navigation',{name:'Умные коллекции'});
  const legacy=smartNav.getByRole('button',{name:'Старое правило',exact:true});
  await legacy.click();
  const search=page.getByRole('combobox',{name:'Поиск по имени, заметке и тегам'});
  await search.fill('временный поиск');
  await page.getByRole('button',{name:'Создать умную коллекцию',exact:true}).click();
  await dialog.getByLabel('Название').fill('Новая коллекция');
  assert.equal(await dialog.getByLabel('Текст поиска').inputValue(),'');
  const tagSearch=dialog.getByRole('combobox',{name:'Найти тег'});
  await tagSearch.fill('Шко');
  const school=dialog.locator('[data-tag-option]').filter({hasText:'Школа'});
  const archive=dialog.locator('[data-tag-option]').filter({hasText:'Архив'});
  await school.click();
  assert.equal(await school.getAttribute('data-tag-sign'),'include');
  await school.click();
  assert.equal(await school.getAttribute('data-tag-sign'),'none');
  await tagSearch.focus();await page.keyboard.press('ArrowDown');await page.keyboard.press('Enter');
  assert.equal(await school.getAttribute('data-tag-sign'),'include');
  await tagSearch.fill('Арх');
  await archive.click({button:'right'});
  assert.equal(await archive.getAttribute('data-tag-sign'),'exclude');
  await archive.click({button:'right'});
  assert.equal(await archive.getAttribute('data-tag-sign'),'none');
  await tagSearch.focus();await page.keyboard.press('Shift+Enter');
  assert.equal(await archive.getAttribute('data-tag-sign'),'exclude');
  const or=dialog.getByRole('button',{name:'OR',exact:true});
  await page.keyboard.press('Control+Alt+o');
  assert.equal(await or.getAttribute('aria-pressed'),'true');
  assert.equal(await dialog.locator('.rs-rule-chips .chip.exclude').innerText(),'NOT Архив');
  await dialog.getByText('Подходит: 3 файла',{exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.smartFixture.writes.length),0,'count/edits must not write');
  await dialog.getByRole('button',{name:'Сохранить',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  await smartNav.getByRole('button',{name:'Новая коллекция',exact:true}).waitFor();
  const writes=()=>page.evaluate(()=>window.smartFixture.writes);
  let rows=await writes();
  assert.equal(rows[0].method,'smart.create');
  assert.equal(rows[0].query.tag_logic,'signed');
  assert.deepEqual(rows[0].query.include,['a']);
  assert.deepEqual(rows[0].query.exclude,['b']);
  assert.equal(rows[0].query.match,'OR');
  const more=smartNav.getByRole('button',{name:'Меню коллекции Старое правило'});
  await legacy.click();
  await search.fill('не сохранять');
  const editRule=async()=>{await more.click();await page.getByRole('button',{name:'Изменить правило',exact:true}).click();await dialog.waitFor()};
  await editRule();
  assert.equal(await dialog.getByLabel('Текст поиска').inputValue(),'');
  await dialog.getByText(/Старый режим/).waitFor();
  await dialog.getByLabel('Текст поиска').fill('черновик');
  await page.keyboard.press('Escape');
  await dialog.waitFor({state:'hidden'});
  await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='Меню коллекции Старое правило');
  assert.equal((await writes()).length,1);
  assert.equal(await search.inputValue(),'не сохранять');
  await editRule();
  await dialog.getByLabel('Текст поиска').fill('сохранённый текст');
  await dialog.getByRole('combobox',{name:'Найти тег'}).fill('Рисунок');
  await page.keyboard.press('Shift+Enter');
  await page.evaluate(()=>{window.smartFixture.fail=true});
  await dialog.getByRole('button',{name:'Сохранить',exact:true}).click();
  await dialog.getByRole('alert').getByText(/Проверочный отказ/).waitFor();
  assert.equal(await dialog.getByLabel('Текст поиска').inputValue(),'сохранённый текст');
  await page.evaluate(()=>{window.smartFixture.fail=false});
  await dialog.getByRole('button',{name:'Сохранить',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  rows=await writes();
  assert.equal(rows.at(-1).method,'smart.update');
  assert.equal(rows.at(-1).id,'legacy');
  assert.equal(rows.at(-1).query.tag_logic,undefined);
  assert.deepEqual(rows.at(-1).query.exclude,['b','c']);
  const bookmark=page.getByRole('button',{name:'Сохранить поиск как умную коллекцию',exact:true});
  await bookmark.click();
  await dialog.getByText(/Старый режим/).waitFor();
  await dialog.getByRole('button',{name:'Отмена',exact:true}).click();
  await page.getByRole('navigation',{name:'Ручные коллекции'}).getByRole('button',{name:'Моя папка',exact:true}).click();
  await page.getByRole('button',{name:'Добавить файлы',exact:true}).waitFor();
  await search.fill('ручной фильтр');
  await bookmark.click();
  assert.equal(await dialog.getByLabel('Текст поиска').inputValue(),'ручной фильтр');
  assert.equal(await dialog.getByLabel('Ручная коллекция').inputValue(),'manual');
  const r=await dialog.boundingBox();await page.mouse.click(r.x-5,r.y+10);
  await dialog.waitFor({state:'hidden'});
  await page.getByRole('button',{name:'Избранное',exact:true}).click();
  await bookmark.click();
  assert.equal(await dialog.getByLabel('Избранное').isChecked(),true);
  await dialog.getByRole('button',{name:'Отмена',exact:true}).click();
  assert.equal((await writes()).length,3);
  assert.ok(await page.evaluate(()=>window.smartFixture.counts.length>0));
  console.log('PASS smart rules: blank/seed/legacy, sidebar ellipsis, keyboard, separate draft, real counts, save failure, focus, manual unchanged');
 }finally{
  await browser?.close();
  await new Promise(resolve=>server.close(resolve));
 }
})().catch(error=>{console.error(error);process.exitCode=1});
