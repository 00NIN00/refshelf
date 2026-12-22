const {test}=require('node:test');
const assert=require('node:assert/strict');
const {translateImport,previewMime,range}=require('./policy.cjs');
test('only main-issued handles translate into import sources',()=>{
 const map=new Map([['cap','C:/fixtures/sea.gif']]);
 assert.deepEqual(translateImport({sources:[{handle:'cap'}],tags:['blue']},map),{sources:[{path:'C:/fixtures/sea.gif'}],tags:['blue']});
 for(const mode of ['quick','full'])assert.equal(translateImport({sources:[{handle:'cap'}],video_validation:mode},map).video_validation,mode);
 assert.throws(()=>translateImport({sources:[{handle:'cap'}],video_validation:'other'},map));
 assert.throws(()=>translateImport({sources:[{path:'x'}]},map));
 assert.throws(()=>translateImport({sources:[{handle:'cap',path:'x'}]},map));
 assert.throws(()=>translateImport({sources:[{handle:'revoked'}]},map));
});
test('preview requires both an approved extension and signature',()=>{
 assert.equal(previewMime('x.GIF',Buffer.from('GIF89a')),'image/gif');
 assert.equal(previewMime('x.gif',Buffer.from('<html>')),null);
 assert.equal(previewMime('x.html',Buffer.from('GIF89a')),null);
});
test('ranges are inclusive and bounded',()=>{
 assert.deepEqual(range('bytes=2-5',8),[2,5]); assert.deepEqual(range('bytes=-2',8),[6,7]); assert.equal(range('bytes=9-',8),false);
});
