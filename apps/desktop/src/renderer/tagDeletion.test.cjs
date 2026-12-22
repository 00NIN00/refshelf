const {test}=require('node:test');
const assert=require('node:assert/strict');
test('tag deletion plan includes each dependent saved rule exactly once and preserves its full snapshot',async()=>{
 const {tagDeletionPlan}=await import('./tagDeletion.ts');
 const query={version:1,text:'portrait',include:[],exclude:[],match:'OR',tag_logic:'signed',types:['png'],favorite:false,untagged:false,collection:null};
 const a={id:'a',name:'positive',query:{...query,include:['keep','delete']}};
 const b={id:'b',name:'negative',query:{...query,exclude:['delete'],tag_logic:'global_exclude'}};
 const c={id:'c',name:'unrelated',query:{...query,include:['keep']}};
 const rows=[a,b,c];
 const plan=tagDeletionPlan(rows,'delete');
 assert.deepEqual(plan,[a,b]);
 assert.deepEqual(tagDeletionPlan(rows,'missing'),[]);
 assert.deepEqual(a.query.include,['keep','delete']);
});
