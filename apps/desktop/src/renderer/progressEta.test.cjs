const {test}=require('node:test');
const assert=require('node:assert/strict');

test('ETA uses real increments, not elapsed time alone, and smooths changes in rate',async()=>{
 const {makeProgressEta}=await import('./progressEta.ts');
 const eta=makeProgressEta();
 assert.equal(eta.sample('job',0,100,0),null);
 assert.equal(eta.sample('job',10,100,500),null,'one increment is not enough');
 assert.equal(eta.sample('job',20,100,1000),4);
 assert.equal(eta.sample('job',20,100,1700),4,'duplicate event cannot make the estimate tick');
 const slower=eta.sample('job',25,100,2000);
 assert.ok(slower>4&&slower<15,'one slow sample is smoothed, not extrapolated directly');
 assert.equal(eta.sample('job',100,100,2200),null);
});

test('ETA resets on stage, total, backward samples and missing denominator',async()=>{
 const {makeProgressEta}=await import('./progressEta.ts');
 const eta=makeProgressEta();
 function prime(scope,start){
  assert.equal(eta.sample(scope,0,100,start),null);
  assert.equal(eta.sample(scope,10,100,start+500),null);
  assert.equal(eta.sample(scope,20,100,start+1000),4);
 }
 prime('copy:file1',0);
 assert.equal(eta.sample('verify:file1',20,100,1100),null);
 assert.equal(eta.sample('verify:file1',40,100,1600),null);
 assert.equal(eta.sample('verify:file1',60,100,2100),1);
 assert.equal(eta.sample('verify:file1',10,100,2400),null);
 assert.equal(eta.sample('verify:file1',12,100,2300),null);
 assert.equal(eta.sample('verify:file1',23,150,2600),null);
 assert.equal(eta.sample('discovery',0,undefined,2800),null);
 prime('scan:folder2',3000);
 eta.clear();
 assert.equal(eta.sample('scan:folder2',90,100,4100),null);
 assert.equal(eta.sample('scan:empty',0,0,4200),null);
});

test('ETA uses coarse localized units rather than a precise countdown',async()=>{
 const {formatProgressEta}=await import('./progressEta.ts');
 assert.equal(formatProgressEta(2.4),'≈ 5 с');
 assert.equal(formatProgressEta(58),'≈ 1 мин');
 assert.equal(formatProgressEta(75),'≈ 2 мин');
 assert.equal(formatProgressEta(5440),'≈ 1 ч 30 мин');
});
