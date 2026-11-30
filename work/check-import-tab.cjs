const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const path=require('node:path');
(async()=>{
 const browser=await chromium.launch({channel:'msedge'});
 try{
  const page=await browser.newPage({viewport:{width:1440,height:950}});
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.goto('file:///'+path.resolve('outputs/index.html').replaceAll('\\','/'));
  await page.keyboard.press('Control+i');
  await page.locator('[data-action="demo-import"]').click();
  assert.equal(await page.locator('#import-tag-input').evaluate(el=>el===document.activeElement),true);
  await page.keyboard.type('прир');await page.keyboard.press('ArrowDown');await page.keyboard.press('Enter');
  assert.match(await page.locator('#import-tags').innerText(),/природа/);
  await page.keyboard.press('Tab');
  assert.equal(await page.locator('#import-collection').evaluate(el=>el===document.activeElement),true);
  await page.keyboard.press('Shift+Tab');
  assert.equal(await page.locator('#import-tag-input').evaluate(el=>el===document.activeElement),true);
  await page.keyboard.type('проверка перехода');await page.keyboard.press('Enter');await page.keyboard.press('Tab');
  assert.equal(await page.locator('#import-collection').evaluate(el=>el===document.activeElement),true);
  await page.keyboard.press('ArrowDown');assert.equal(await page.locator('#import-collection').inputValue(),'c1');
  await page.keyboard.press('Control+Enter');
  assert.equal(await page.locator('#dialog').isVisible(),false);
  assert.equal(await page.evaluate(()=>db.files.length),19);
  assert.equal(await page.evaluate(()=>fileById(selected).collections.includes('c1')),true);
  assert.equal(await page.evaluate(()=>fileById(selected).tags.length),2);
  assert.deepEqual(errors,[]);
  console.log('PASS: autocomplete/Enter, Tab to collection, Shift+Tab back, arrows to choose, Ctrl+Enter import; no page errors.');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
