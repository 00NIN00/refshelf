'use strict';
const {test}=require('node:test');const assert=require('node:assert/strict');
test('Linux physical moves require every selected card to be confirmed owned and available',async()=>{
 const {physicalMoveAllowed,physicalSelectionAllowed}=await import('./fileMoves.ts');
 const owned={id:'owned',own_path:'media/owned/file.png',state:'available'};
 const external={id:'external',own_path:null,state:'available'};
 const missing={id:'missing',own_path:'media/missing/file.png',state:'missing'};
 const cards=[owned,external,missing,{id:'partial'}];
 assert.equal(physicalMoveAllowed('linux',owned),true);
 assert.equal(physicalMoveAllowed('linux',external),false);
 assert.equal(physicalMoveAllowed('linux',missing),false);
 assert.equal(physicalSelectionAllowed('linux',['owned'],cards),true);
 for(const ids of [['owned','external'],['owned','missing'],['owned','partial'],['owned','unknown'],[]]) assert.equal(physicalSelectionAllowed('linux',ids,cards),false);
 assert.equal(physicalSelectionAllowed('win32',['owned','external','unknown'],cards),true);
});
