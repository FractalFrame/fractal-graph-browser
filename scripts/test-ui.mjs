import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source = readFileSync(new URL('../crates/graph-web/static/results.js', import.meta.url), 'utf8');
const {validateImport, summaryText, filterResults, browseLocation, pageItems, bytes} = await import(`data:text/javascript;base64,${Buffer.from(source).toString('base64')}`);
const matching = (items, text) => filterResults(items,[{kind:'include',text}]).items;
const item = {key:'item:d:a', name:'<img src=x onerror=alert(1)>', kind:'file', size:6, modified:null, web_url:null, reference:{kind:'item', drive_id:'d', item_id:'a'}, parent:null, rank:1, summary:'example', remote:false, properties:{name:'example'}};
const collection = {format:'fractal-graph-browser-results', schema_version:1, captured_at:1, job:{kind:'search',state:'completed',message:'Complete'}, items:[item]};
assert.equal(validateImport(structuredClone(collection)).items[0].name,item.name);
assert.equal(pageItems([item,{...item,key:'b',name:'Budget'}],0,1,'name')[0].name,item.name);
assert.equal(pageItems([item,{...item,key:'b',name:'Budget'}],1,1,null)[0].key,'b');
assert.equal(bytes(1024),'1.00 KiB');
const rows = [
  {...item, key:'invoice', name:'Invoice [2026].pdf', web_url:'https://example.sharepoint.com/Finance/Invoice.pdf', summary:'<c0>Quarterly</c0> receipt &amp; total <ddd/>'},
  {...item, key:'budget', name:'Budget.xlsx', web_url:'https://example.sharepoint.com/Planning/Budget.xlsx', summary:'Projected spend'},
];
assert.deepEqual(matching(rows,'INVOICE').map(item=>item.key),['invoice']);
assert.deepEqual(matching(rows,'finance').map(item=>item.key),['invoice']);
assert.deepEqual(matching(rows,'spend').map(item=>item.key),['budget']);
assert.deepEqual(matching(rows,'[2026]').map(item=>item.key),['invoice']);
assert.deepEqual(matching(rows,'quarterly receipt & total').map(item=>item.key),['invoice']);
assert.equal(summaryText(rows[0].summary),'Quarterly receipt & total …');
assert.equal(summaryText('<img src=x onerror=alert(1)>Context &#38; &#x26; notes'),'Context & & notes');
assert.equal(summaryText('&lt;script&gt;literal&lt;/script&gt;'),'<script>literal</script>');
assert.equal(summaryText(null),'');
assert.equal(matching(rows,'invoice OR budget').length,0);
assert.equal(matching(rows,'   '),rows);
assert.equal(pageItems(matching(rows,'budget'),0,50,null)[0].key,'budget');
assert.equal(matching([...rows,{...rows[0],key:'new'}],'invoice').length,2);
assert.equal(rows.length,2);
const baking = [
  {...item,key:'soda',name:'Bread baking with soda',summary:'A quick loaf'},
  {...item,key:'yeast',name:'Bread baking',summary:'Add yeast and water'},
  {...item,key:'griddle',name:'Workshop notes',summary:'BREAD BAKING on a griddle'},
  {...item,key:'cake',name:'Cake baking',summary:'Yeast icing'},
];
const rules=[{kind:'include',text:'Bread baking'},{kind:'exclude',text:'yeast'}];
const pipeline=filterResults(baking,rules);
assert.deepEqual(pipeline.items.map(item=>item.key),['soda','griddle']);
assert.deepEqual(pipeline.steps,[{before:4,after:3,active:true},{before:3,after:2,active:true}]);
assert.deepEqual(filterResults(baking,[...rules,{kind:'include',text:'soda'}]).items.map(item=>item.key),['soda']);
assert.deepEqual(filterResults(baking,[...rules,{kind:'exclude',text:'griddle'}]).items.map(item=>item.key),['soda']);
assert.deepEqual(filterResults(baking,[rules[1],rules[0]]).steps,[{before:4,after:2,active:true},{before:2,after:2,active:true}]);
assert.equal(filterResults(baking,[{kind:'exclude',text:'   '}]).items,baking);
assert.equal(filterResults(baking,[]).items,baking);
assert.deepEqual(filterResults(rows,[{kind:'exclude',text:'invoice'},{kind:'include',text:'invoice'}]).items,[]);
const authorMatch={...item,name:'Bread baking',summary:'Soda bread',properties:{createdBy:{user:{displayName:'Yeast Baker'}}}};
assert.equal(filterResults([authorMatch],rules).items.length,0);
assert.equal(filterResults([{...item,properties:{yeast:'Different value'}}],[{kind:'exclude',text:'yeast'}]).items.length,1);
const withParent={...item,parent:{kind:'item',item_id:'parent'},reference:{kind:'item',drive_id:'d',item_id:'a'}};
assert.equal(browseLocation(withParent).resource.drive_id,'d');
assert.equal(browseLocation(withParent).resource.item_id,'parent');
assert.equal(browseLocation(withParent).revealKey,item.key);
assert.equal(browseLocation({...item,kind:'folder'}).resource,item.reference);
assert.equal(browseLocation(item),null);
assert.equal(browseLocation({...item,kind:'item',parent:withParent.parent}),null);
assert.equal(browseLocation({...item,properties:{parentReference:{driveId:'d',path:'/drives/d/root:/Folder%20A'}}}).resource.path,'Folder A');
assert.equal(browseLocation({...item,properties:{parentReference:{driveId:'d',path:'/drives/d/root:'}}}).resource.kind,'drive');
assert.equal(browseLocation({...item,remote:true,properties:{parentReference:{driveId:'other',id:'alias-parent'}}}),null);
for (const mutate of [v=>v.schema_version=2,v=>v.items.push(v.items[0]),v=>v.items[0].reference.kind='proxy',v=>v.items[0].properties.authorization='secret',v=>v.items[0].reference.arbitrary_url='https://evil.example',v=>v.items[0].size=-1]) {
  const value=structuredClone(collection); mutate(value); assert.throws(()=>validateImport(value));
}
console.log('Passed UI data checks: ordered include/exclude rules, parent navigation, import validation, pagination and formatting.');
