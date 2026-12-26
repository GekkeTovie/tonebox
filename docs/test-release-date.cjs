// No real Spotify client, account, media or network. Run: node --test docs/test-release-date.cjs
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const helper=fs.readFileSync(path.join(__dirname,'../src/bridge.js'),'utf8');
function fixture(request){
  const ctx={window:{},Spicetify:{Platform:{username:'a'},GraphQL:{Definitions:{getAlbum:{},queryArtistOverview:{}},Request:request}}};
  vm.runInNewContext(helper,ctx);
  return ctx.window.__tonebox;
}
const album=date=>({data:{albumUnion:{name:'Fixture',type:'SINGLE',date,coverArt:{sources:[]},artists:{items:[]},tracksV2:{items:[]}}}});
const artist=date=>({data:{artistUnion:{profile:{name:'Artist'},discography:{topTracks:{items:[]},albums:{items:[{releases:{items:[{uri:'spotify:album:a',name:'Release',type:'ALBUM',date,coverArt:{sources:[]}}]}}]}}}}});
test('album release dates show day, month and year when Spotify gives them',async()=>{
  const api=fixture(async()=>album({isoString:'1969-09-26T00:00:00Z',precision:'DAY'}));
  assert.equal((await api.album('spotify:album:a')).released,'26 September 1969');
});
test('album release dates fall back to month and year, then year only',async()=>{
  let date={isoString:'2020-05-01T00:00:00Z',precision:'MONTH'};
  const api=fixture(async()=>album(date));
  assert.equal((await api.album('spotify:album:a')).released,'May 2020');
  date={isoString:'1999-01-01T00:00:00Z',precision:'YEAR'};
  assert.equal((await api.album('spotify:album:a')).released,'1999');
  date={};
  assert.equal((await api.album('spotify:album:a')).released,'');
});
test('artist discography cards use the release date fields and keep the type',async()=>{
  const api=fixture(async()=>artist({year:2026,month:10,day:2,precision:'DAY'}));
  assert.equal((await api.artist('spotify:artist:a')).related[0].sub,'2 October 2026 • ALBUM');
});
test('artist discography cards fall back to month and year without a day',async()=>{
  let date={year:2020,month:5,precision:'MONTH'};
  const api=fixture(async()=>artist(date));
  const rel=await api.artist('spotify:artist:a');
  assert.equal(rel.related[0].sub,'May 2020 • ALBUM');
  date={year:1999,precision:'YEAR'};
  const api2=fixture(async()=>artist(date));
  assert.equal((await api2.artist('spotify:artist:a')).related[0].sub,'1999 • ALBUM');
});
