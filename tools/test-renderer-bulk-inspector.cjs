'use strict';
const {chromium}=require('playwright'),fs=require('node:fs/promises'),http=require('node:http'),path=require('node:path'),assert=require('node:assert/strict');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
(async()=>{
 let browser;const server=http.createServer(async(req,res)=>{try{
  const file=path.join(out,req.url==='/'?'index.html':req.url);res.setHeader('content-type',{'.js':'text/javascript','.css':'text/css'}[path.extname(file)]||'text/html');res.end(await fs.readFile(file))
 }catch{res.writeHead(404).end()}});
 await new Promise(r=>server.listen(0,'127.0.0.1',r));
 try {
  browser=await chromium.launch({channel:'msedge',headless:true});const failures=[];
  async function run(name,action){
   const page=await browser.newPage({viewport:{width:1440,height:940}});page.setDefaultTimeout(4200);
   try{
    await page.addInitScript(()=>{
     const cards=[['a','Первая',true,'Оригинал A'],['b','Вторая',false,'Оригинал B'],['c','Другая',true,'Не трогать C']]
      .map(([id,name,favorite,note])=>({id,name,favorite,note,media_type:'jpeg',state:'missing',byte_size:1,tags:[],collections:[]}));
     let onChange,revision=1;
     const test={cards,reads:[],writes:[],accepted:[],revision:()=>revision,external:(id,note)=>{cards.find(c=>c.id===id).note=note;revision++}};window.fixture=test;
     window.refshelf={
      onConnectionLost(){return()=>{}},onCatalogChanged(fn){onChange=fn;return()=>{}},
      async pickLibrary(){return {id:'sample-library',catalog_revision:revision}},
      async prepareMediaDrag(){return {token:'mock',failed:[]}},
      async request(method,p={}){
       if(method==='library.info')return {id:'sample-library',catalog_revision:revision};
       if(method==='catalog.search'){
        const rows=cards.filter(c=>!p.query.favorite||c.favorite);
        return {items:rows.map(c=>({...c})),total:rows.length,next_page:null,catalog_revision:revision};
       }
       if(method==='item.info')return {...cards.find(c=>c.id===p.id)};
       if(method==='item.metadata'){
        test.reads.push([...p.ids]);const rows=p.ids.map(id=>cards.find(c=>c.id===id));
        assertRows(rows);
        const first=rows[0].note,kind=rows.every(c=>c.note===first)?'common':'mixed';
        return {total:rows.length,favorite_count:rows.filter(c=>c.favorite).length,note:kind==='common'?{kind,value:first}:{kind},catalog_revision:revision};
       }
       if(method==='item.edit_many'||method==='item.edit'){
        const ids=p.ids??[p.id],col='favorite' in p?'favorite':'note';
        test.writes.push({method,ids:[...ids],value:p[col],column:col,expected:p.expected_revision,revision});
        if(p.expected_revision!==undefined&&p.expected_revision!==revision)throw Error('stale_page: Catalog changed');
        const rows=ids.map(id=>cards.find(c=>c.id===id));
        assertRows(rows);const changed=rows.filter(c=>c[col]!==p[col]);
        changed.forEach(c=>{c[col]=p[col]});test.accepted.push({ids:[...ids],column:col,value:p[col]});
        if(changed.length){const next=++revision;setTimeout(()=>onChange?.({catalog_revision:next}),0)}
        return method==='item.edit_many'?{affected:changed.length}:{...rows[0]};
       }
       return [];
      }
     };
     function assertRows(rows){if(!rows.length||rows.some(c=>!c))throw Error('Bad fixture ID')}
    });
    await page.goto('http://127.0.0.1:'+server.address().port);
    await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
    await page.locator('[data-item-id=a]').waitFor();await action(page);console.log('PASS '+name);
   }catch(e){failures.push(e);console.error('FAIL '+name+' '+e.message)}
   finally{await page.close()}
  }
  const card=(page,id)=>page.locator('[data-item-id='+id+']');
  async function choose(page,a,b){await card(page,a).click();await card(page,b).click({modifiers:['Control']})}
  const groupNote=page=>page.getByRole('textbox',{name:'Заметка для выбранных файлов',exact:true});
  const groupSave=page=>page.getByRole('button',{name:'Сохранить для 2 файлов',exact:true});
  const confirm=page=>page.getByRole('checkbox',{name:/Заменить разные заметки/});
  const snapshot=page=>page.evaluate(()=>({writes:window.fixture.writes,cards:window.fixture.cards,accepted:window.fixture.accepted}));
  await run('mixed star applies all, then removes all; group rename blocked and representative remains selected',async page=>{
   await choose(page,'a','b');
   const add=page.getByRole('button',{name:'Добавить все в избранное',exact:true});
   const remove=page.getByRole('button',{name:'Убрать все из избранного',exact:true});
   await add.waitFor();assert.equal(await add.getAttribute('aria-pressed'),'mixed');
   assert.equal(await page.getByRole('button',{name:'Переименовать файл',exact:true}).count(),0);
   await page.keyboard.press('F2');assert.equal(await page.locator('dialog[open]').count(),0);
   await page.keyboard.press('f');await remove.waitFor();
   assert.equal(await remove.getAttribute('aria-pressed'),'true');
   // The aggregate must have refreshed before the next write.
   await page.waitForFunction(()=>document.querySelector('[aria-label="Убрать все из избранного"]')?.getAttribute('aria-disabled')==='false');
   await remove.click();
   await page.waitForFunction(()=>window.fixture.writes.length===2);
   const state=await snapshot(page);
   assert.deepEqual(state.writes.map(w=>[w.method,w.ids,w.value]),[['item.edit_many',['a','b'],true],['item.edit_many',['a','b'],false]]);
   assert.deepEqual(state.cards.map(c=>c.favorite),[false,false,true]);
   await card(page,'b').click({modifiers:['Control']});
   await page.locator('.file-title').getByText('Первая',{exact:true}).waitFor();
   await page.getByRole('button',{name:'Переименовать файл',exact:true}).waitFor();
  });
  await run('mixed note has no prefill, requires explicit confirmation, cancel and selection change discard edits',async page=>{
   await choose(page,'a','b');
   const note=groupNote(page);await note.waitFor();await page.getByText('У выбранных файлов разные заметки.',{exact:true}).waitFor();
   assert.equal(await note.inputValue(),'');
   await note.press('Control+Enter');assert.equal((await snapshot(page)).writes.length,0);
   await note.fill('will discard');await page.locator('.rs-bulk-note').getByRole('button',{name:'Отменить',exact:true}).click();
   assert.equal(await note.inputValue(),'');
   await note.fill('only first group draft');
   await card(page,'b').click({modifiers:['Control']});await card(page,'c').click({modifiers:['Control']});
   await page.getByText('У выбранных файлов разные заметки.',{exact:true}).waitFor();assert.equal(await note.inputValue(),'');
   await choose(page,'a','b');await note.fill('Общая версия');
   await note.press('Control+Enter');assert.equal((await snapshot(page)).writes.length,0);
   await confirm(page).check();await note.press('Control+Enter');
   await page.waitForFunction(()=>window.fixture.accepted.length===1);
   const saved=await snapshot(page);
   assert.deepEqual(saved.writes.map(w=>[w.ids,w.value,w.expected]),[[['a','b'],'Общая версия',1]]);
   assert.deepEqual(saved.cards.map(c=>c.note),['Общая версия','Общая версия','Не трогать C']);
   await page.waitForFunction(()=>document.querySelector('#rs-bulk-note')?.value==='Общая версия'&&!document.querySelector('.rs-bulk-note input[type=checkbox]'));
   await page.getByRole('button',{name:'Очистить заметки для всех',exact:true}).click();
   await groupSave(page).click();await page.waitForFunction(()=>window.fixture.accepted.length===2);
   assert.deepEqual((await snapshot(page)).cards.map(c=>c.note),['','','Не трогать C']);
  });
  await run('concurrent note change rejects the whole batch and requires a newly confirmed baseline',async page=>{
   await choose(page,'a','b');
   const note=groupNote(page);await note.fill('новая заметка');await confirm(page).check();
   await page.evaluate(()=>window.fixture.external('b','Обновлено в другом окне'));
   await groupSave(page).click();
   await page.getByText(/Каталог изменился после начала редактирования/).waitFor();
   assert.equal((await snapshot(page)).accepted.length,0);
   assert.deepEqual((await snapshot(page)).cards.map(c=>c.note),['Оригинал A','Обновлено в другом окне','Не трогать C']);
   assert.equal(await note.inputValue(),'новая заметка');
   assert.equal(await groupSave(page).isDisabled(),true);
   await page.getByRole('button',{name:'Использовать текущие данные',exact:true}).click();
   assert.equal(await confirm(page).isChecked(),false);
   await confirm(page).check();await groupSave(page).click();
   await page.waitForFunction(()=>window.fixture.accepted.length===1);
   const saved=await snapshot(page);
   assert.deepEqual(saved.writes.map(w=>w.expected),[1,2]);
   assert.deepEqual(saved.cards.map(c=>c.note),['новая заметка','новая заметка','Не трогать C']);
  });
  await run('bulk removal from Favorites cannot leave invisible targets selected',async page=>{
   const favorites=page.getByRole('button',{name:'Избранное',exact:true});await favorites.click();
   await card(page,'b').waitFor({state:'detached'});
   await choose(page,'a','c');
   await page.getByRole('button',{name:'Убрать все из избранного',exact:true}).click();
   await card(page,'a').waitFor({state:'detached'});await card(page,'c').waitFor({state:'detached'});
   await favorites.focus();await page.keyboard.press('Delete');
   assert.equal(await page.locator('dialog[open]').count(),0);
   assert.deepEqual((await snapshot(page)).writes.map(w=>w.ids),[['a','c']]);
  });
  if(failures.length)throw Error(failures.length+' bulk inspector case(s) failed');
 }finally{await browser?.close();await new Promise(r=>server.close(r))}
})().catch(e=>{console.error(e.message);process.exitCode=1;});
