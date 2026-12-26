// No real Spotify client, account, media or network. Run: node --test docs/test-personal-playlists.cjs
const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs'),path=require('node:path'),vm=require('node:vm');
const helper=fs.readFileSync(path.join(__dirname,'../src/bridge.js'),'utf8');
const uri=n=>'spotify:playlist:'+String(n).padStart(22,'0');
const row=(n,name,extra={})=>({type:'playlist',uri:uri(n),name,...extra});
function fixture(p){
  const ctx={window:{},Spicetify:{Platform:p}};
  vm.runInNewContext(helper,ctx);
  return ctx.window.__tonebox;
}
test('real ownership and personalized flags, not localized display names or impersonators',async()=>{
  const items=[row(1,'Entdecke die Woche',{owner:{uri:'spotify:user:spotify',displayName:'Éditeur'}}),
    row(2,'Découvertes',{isPersonalized:true}),row(3,'Discover Weekly',{owner:{name:'Spotify',username:'lookalike'}}),
    row(4,'Editorial',{owner:{id:'spotify'}}),row(1,'duplicate',{isPersonalized:true})];
  const api=fixture({username:'a',LibraryAPI:{getContents:async()=>({items})}});
  const r=await api.library();assert.deepEqual([...r.spotify],[uri(1),uri(4)]);
  assert.deepEqual([...r.personalized],[uri(2)]);assert.equal(r.cards.length,4);assert.equal(r.account,'a');assert.equal(r.next,null);
});
test('sidebar playlist editability prefers the metadata permission and falls back to add permission',async()=>{
  const items=[
    row(1,'meta yes add no',{isOwnedBySelf:true,canEditMetadata:true,canAddTo:false}),
    row(2,'meta no add yes',{isOwnedBySelf:true,canEditMetadata:false,canAddTo:true}),
    row(3,'fallback add no',{isOwnedBySelf:true,canAddTo:false}),
    row(4,'fallback add yes',{isOwnedBySelf:true,canAddTo:true}),
  ];
  const api=fixture({username:'a',LibraryAPI:{getContents:async()=>({items})}});
  const r=await api.library();assert.deepEqual([...r.cards.map(c=>c.editable)],[true,false,false,true]);
});
test('existing library command only fetches the next page on demand and preserves provider cursor semantics',async()=>{
  const calls=[];const api=fixture({username:'a',LibraryAPI:{getContents:async({offset})=>{
    calls.push(offset);return offset===0?{totalLength:3,items:[row(1,'first'),row(2,'next')]}:{totalLength:3,items:[row(3,'last',{owner:{username:'spotify'}})]};}}});
  const first=await api.library();assert.deepEqual(calls,[0]);assert.equal(first.next,2);
  assert.equal((await api.library(2,'b')).status,'changed');assert.deepEqual(calls,[0]);
  const last=await api.library(2,'a');assert.deepEqual([...last.spotify],[uri(3)]);assert.equal(last.next,null);assert.deepEqual(calls,[0,2]);
});
test('no account and account change while library is in flight give no personal rows',async()=>{
  const p={username:'',LibraryAPI:{getContents:async()=>({items:[row(1,'secret',{isPersonalized:true})]})}};
  const api=fixture(p);const guest=await api.library();assert.equal(guest.personalized.length,0);assert.equal(guest.next,null);
  p.username='a';p.LibraryAPI.getContents=async()=>{p.username='b';return{items:[row(1,'old account')]};};
  const changed=await api.library();assert.equal(changed.status,'changed');assert.equal(changed.cards.length,0);
});
test('429 obeys Retry-After, no retries or API fanout; other accounts are independent',async()=>{
  let n=0;const p={username:'a',LibraryAPI:{getContents:async()=>{n++;throw{status:429,headers:{'retry-after':'240'}};}}};
  const api=fixture(p);const r=await api.library();assert.equal(r.status,'limited');assert.equal(r.retry,240);
  await api.library();assert.equal(n,1);p.username='b';await api.library();assert.equal(n,2);p.username='a';await api.library();assert.equal(n,2);
});
for (const status of [403,404,429,503]) test('readable metadata survives track-list '+status+' without retries, suggestions or playback',async()=>{
  const calls=[];const p={username:'test',PlaylistAPI:{getMetadata:async()=>{calls.push('meta');return{name:'Real title',owner:{username:'spotify'}};},
    getContents:async()=>{calls.push('contents');throw{status};}}};
  const r=await fixture(p).playlist(uri(1));assert.equal(r.name,'Real title');assert.equal(r.ctx,uri(1));assert.equal(r.tracks.length,0);
  assert.equal(r.items_status,status===429?'limited':status===503?'failed':'unavailable');assert.deepEqual(calls,['meta','contents']);
});
test('explicitly denied metadata does not cause a second lookup',async()=>{
  let contents=0;const api=fixture({username:'test',PlaylistAPI:{getMetadata:async()=>{throw{status:403};},getContents:async()=>{contents++;}}});
  const r=await api.playlist(uri(1));assert.equal(r.items_status,'unavailable');assert.equal(contents,0);
});
test('genuinely empty list distinct from unavailable or malformed response; normal authorized track metadata unaffected',async()=>{
  const p={username:'a',PlaylistAPI:{getMetadata:async()=>({name:'saved'}),getContents:async()=>({items:[]})}};
  const api=fixture(p);const r=await api.playlist(uri(1));assert.equal(r.items_status,'');assert.equal(r.tracks.length,0);
  p.PlaylistAPI.getContents=async()=>({});assert.equal((await api.playlist(uri(1))).items_status,'failed');
  p.PlaylistAPI.getContents=async()=>({items:[{uri:'spotify:track:synthetic',name:'Fixture only'}]});assert.equal((await api.playlist(uri(1))).tracks[0].name,'Fixture only');
});
test('stale response across account switch cannot return other listener metadata',async()=>{
  const p={username:'a',PlaylistAPI:{getMetadata:async()=>({name:'A only'}),getContents:async()=>{p.username='b';return{items:[]};}}};
  await assert.rejects(fixture(p).playlist(uri(1)),/account changed/);
});

test('a playlist Retry-After also gates other tracks metadata and library reads for the same account',async()=>{
  let lookups=0; const p={username:'a',PlaylistAPI:{getMetadata:async()=>{lookups++;return{name:'Allowed title'};},
    getContents:async()=>{throw{status:429,headers:{'retry-after':'240'}};}},
    LibraryAPI:{getContents:()=>{throw Error('must not be reached');}}};
  const api=fixture(p);
  assert.equal((await api.playlist(uri(1))).retry_seconds,240);
  assert.equal((await api.playlist(uri(2))).items_status,'limited');
  assert.equal((await api.library()).status,'limited');
  assert.equal(lookups,1);
});
test('unreadable metadata is different from denied metadata; official contents still work after a transient title error',async()=>{
  const p={username:'a',PlaylistAPI:{getMetadata:async()=>{throw{status:500};},
    getContents:async()=>({items:[null,{name:'Synthetic track',uri:'spotify:track:fixture'}]})}};
  const r=await fixture(p).playlist(uri(1)); assert.equal(r.items_status,'');assert.equal(r.tracks.length,1);assert.equal(r.tracks[0].idx,1);
});
test('an empty contents payload with a known nonzero total is not an empty playlist',async()=>{
  const p={username:'a',PlaylistAPI:{getMetadata:async()=>({name:'Title',totalLength:30}),getContents:async()=>({items:[]})}};
  assert.equal((await fixture(p).playlist(uri(1))).items_status,'unavailable');
});

for (const tier of ["free","premium"]) test(tier + ": known weekly ID reads same account, real ordered metadata only, no playback",async()=>{
  let reads=0;
  const items=[{uri:"spotify:track:"+String(2).padStart(22,"0"),name:"Second"},{uri:"spotify:track:"+String(1).padStart(22,"0"),name:"First"},{uri:"spotify:track:"+String(2).padStart(22,"0"),name:"Second"}];
  const platform={username:"current",product:tier,PlaylistAPI:{
    getMetadata:async u=>{assert.equal(u,uri(1));return {name:"Verified mix"};},
    getContents:async(u,opts)=>{assert.equal(u,uri(1));assert.equal(opts.limit,100);reads++;return {items};}
  }};
  const result=await fixture(platform).weekly(uri(1),"current");
  assert.deepEqual([...result.tracks].map(t=>t.name),["Second","First","Second"]);
  assert.equal(result.source_account,"current");assert.equal(result.items_status,"");assert.equal(reads,1);
});
test("weekly O(1) bounded and honest when the provider ignores its requested limit",async()=>{
  const items=Array.from({length:145},(_,i)=>({uri:"spotify:track:"+String(i).padStart(22,"0"),name:"Fixture "+i}));
  const platform={username:"a",PlaylistAPI:{getMetadata:async()=>({}),getContents:async()=>({items})}};
  const r=await fixture(platform).weekly(uri(1),"a");
  assert.equal(r.tracks.length,100);assert.equal(r.truncated,true);assert.equal(r.tracks[99].name,"Fixture 99");
});
test("weekly never probes without matching identity and real playlist URI",async()=>{
  const api=fixture({username:"a",get PlaylistAPI(){assert.fail("no engine read");}});
  for(const [u,a] of [[uri(1),""],[uri(1),"other"],["https://open.spotify.com/playlist-format/discover-weekly","a"],["spotify:track:123","a"]]){
    await assert.rejects(api.weekly(u,a),/changed/);
  }
});
test("weekly refuses late account switches and withheld or malformed lists, no alternate request",async()=>{
  for (const status of [401,403,404,429]) {
    const calls=[];const p={username:"a",PlaylistAPI:{getMetadata:async()=>({name:"Weekly"}),getContents:async()=>{calls.push("read");throw {status};}}};
    const r=await fixture(p).weekly(uri(1),"a");
    assert.equal(r.items_status,status===429?"limited":"unavailable");assert.equal(r.tracks.length,0);assert.deepEqual(calls,["read"]);
  }
  const p={username:"a",PlaylistAPI:{getMetadata:async()=>({}),getContents:async()=>({items:[null,{}]})}};
  const api=fixture(p);assert.equal((await api.weekly(uri(1),"a")).items_status,"unavailable");
  p.PlaylistAPI.getContents=async()=>{p.username="b";return {items:[]};};
  await assert.rejects(api.weekly(uri(1),"a"),/changed/);
});

test("explicit logout never falls back to initialUser cached identity for weekly lookup", async()=>{
 const p={username:"",initialUser:{username:"previous"},get PlaylistAPI(){assert.fail("no lookup after logout");}};
 await assert.rejects(fixture(p).weekly(uri(1),"previous"),/changed/);
});

test("weekly projects only bounded display fields, ignoring art, unrelated URI and extra metadata",async()=>{
 const trackId="spotify:track:"+String(7).padStart(22,"0");
 const p={username:"a",PlaylistAPI:{getMetadata:async()=>({name:"Weekly",description:"not cached"}),getContents:async()=>({items:[
  {uri:"https://bad.invalid/media",name:"Not a track"}, {uri:trackId,name:"a".repeat(1600),artists:Array.from({length:64},()=>({name:"Fixture",uri:"file:///not-an-artist"})),album:{images:[{url:"https://bad.invalid/img"}]}}
 ]})}};
 const r=await fixture(p).weekly(uri(1),"a");
 assert.equal(r.partial,true);assert.equal(r.tracks.length,1);assert.equal(r.tracks[0].name.length,512);assert.equal(r.tracks[0].artists.length,32);
 assert.equal(r.tracks[0].artists[0].uri,"");assert.ok(!JSON.stringify(r).includes("bad.invalid"));assert.ok(!JSON.stringify(r).includes("not cached"));
});

// Same stable real URI across saved/visible history sources; no title guessing, track lookup or play.
for (const tier of ["free","premium"]) test(tier+": first-launch index uses actual sidebar/history playlist identities",async()=>{
 let historyReads=0,libraryReads=0;
 const p={username:"listener",product:tier,LibraryAPI:{getContents:async({offset,limit})=>{libraryReads++;assert.equal(limit,300);assert.equal(offset,0);return {items:[row(1,"Discover Weekly",{owner:{username:"spotify"}}),row(2,"Discover Weekly",{isPersonalized:true}),row(1,"Discover Weekly duplicate")],totalLength:3};}},PlayHistoryAPI:{getContents:async({limit,offset})=>{historyReads++;assert.equal(limit,50);assert.equal(offset,0);return {items:[row(1,"Discover Weekly"),row(3,"History playlist"),row(3,"History duplicate"),{type:"track",uri:"spotify:track:fake",name:"Discover Weekly"},{type:"track",context:{uri:uri(4),name:"Real history context"}},{type:"track",context:{uri:"spotify:album:123"}},{type:"playlist",uri:"https://bad.invalid"}]};}},get PlaylistAPI(){assert.fail("Index must not fetch playlist contents");}};
 const api=fixture(p), saved=await api.library(0,"listener"), recent=await api.historyPlaylists("listener");
 assert.deepEqual([...saved.cards].map(x=>x.uri),[uri(1),uri(2)]);
 assert.deepEqual([...recent.cards].map(x=>x.uri),[uri(1),uri(3),uri(4)]);
 assert.equal(saved.cards[0].name,saved.cards[1].name);assert.equal(libraryReads,1);assert.equal(historyReads,1);
 assert.ok(!JSON.stringify(recent).includes("spotify:track:"));
 assert.ok(recent.cards.every(x=>!x.own&&!x.edit&&!x.pinned));
});
test("history-only index reads at most 50 entries, honors identity and never invents playlist IDs",async()=>{
 const p={username:"a",PlayHistoryAPI:{getContents:async()=>({items:Array.from({length:75},(_,n)=>row(n,"Same title"))})}};const api=fixture(p);
 assert.equal((await api.historyPlaylists("a")).cards.length,50);
 assert.equal((await api.historyPlaylists("b")).status,"changed");
 p.PlayHistoryAPI.getContents=async()=>{p.username="b";return {items:[row(1,"A only")]};};
 const stale=await api.historyPlaylists("a");assert.equal(stale.status,"changed");assert.equal(stale.cards.length,0);
 p.username="";assert.equal((await api.historyPlaylists("a")).status,"changed");
 assert.equal((await api.library()).status,"changed");
});
test("0 or denied visible-history playlist contexts is not an excuse to try another endpoint; retry-after respected",async()=>{
 let reads=0;const p={username:"a",PlayHistoryAPI:{getContents:async()=>{reads++;throw{status:429,headers:{"retry-after":"120"}}}},get LibraryAPI(){assert.fail("No alternate lookup");}};
 const api=fixture(p);assert.equal((await api.historyPlaylists("a")).retry,120);assert.equal((await api.historyPlaylists("a")).status,"limited");assert.equal(reads,1);
 p.username="b";p.PlayHistoryAPI.getContents=async()=>({items:[{type:"track",name:"Discover Weekly"}]});
 const noIds=await api.historyPlaylists("b");assert.equal(noIds.status,"ok");assert.equal(noIds.cards.length,0);
});
test("bounded library pages, overfull response and maximum index terminate honestly",async()=>{
 let reads=0;const p={username:"a",LibraryAPI:{getContents:async()=>{reads++;return{items:Array.from({length:450},(_,i)=>row(i,"Fixture")),totalLength:20000};}}};const api=fixture(p);
 const start=await api.library(0,"a");assert.equal(start.cards.length,300);assert.equal(start.next,300);
 const last=await api.library(11700,"a");assert.equal(last.next,null);assert.equal(last.truncated,true);
 assert.equal((await api.library(12000,"a")).status,"changed");assert.equal(reads,2);
});
test("opening a playlist asks Spotify to resync before reading fresh metadata",async()=>{
 const order=[];const p={username:"a",PlaylistAPI:{
   resync:async u=>{order.push("resync:"+u);},
   getMetadata:async()=>{order.push("meta");return{name:"Fresh title",description:"Fresh desc",images:[{url:"spotify:image:0102030405060708090a0b0c0d0e0f1011121314",label:"standard"}],owner:{displayName:"Jason",username:"a"}};},
   getContents:async()=>{order.push("contents");return{items:[]};},
 }};
 const r=await fixture(p).playlist(uri(1),1000,true);
 assert.deepEqual(order,["resync:"+uri(1),"meta","contents"]);assert.equal(r.name,"Fresh title");assert.equal(r.img,"https://i.scdn.co/image/0102030405060708090a0b0c0d0e0f1011121314");assert.equal(r.desc,"Fresh desc");assert.equal(r.own,true);assert.equal(r.editable,true);assert.equal(r.custom_img,true);
});
test("playlist refresh resyncs and reads tracks even when the count is unchanged",async()=>{
 let contents=0;let editable=true;const order=[];const p={username:"a",PlaylistAPI:{
   resync:async u=>{order.push("resync:"+u);},
   getMetadata:async()=>{order.push("meta");return{name:"Fresh title",description:"Fresh desc",totalLength:3,canEditMetadata:editable,images:[{url:"spotify:image:0102030405060708090a0b0c0d0e0f1011121314",label:"standard"}],owner:{displayName:"Jason",username:"a"}};},
   getContents:async()=>{contents++;order.push("contents");return{items:[{uri:"spotify:track:one",name:"One"},{uri:"spotify:track:two",name:"Two"},{uri:"spotify:track:three",name:"Three"}],totalLength:3};},
 }};
 const api=fixture(p);
 const fresh=await api.playlistRefresh(uri(1));
 assert.deepEqual(order,["resync:"+uri(1),"meta","contents"]);assert.equal(contents,1);assert.equal(fresh.tracks.length,3);assert.equal(fresh.tracks[2].name,"Three");assert.equal(fresh.own,true);assert.equal(fresh.editable,true);assert.equal(fresh.custom_img,true);assert.equal(fresh.img,"https://i.scdn.co/image/0102030405060708090a0b0c0d0e0f1011121314");
 editable=false;
 const restricted=await api.playlistRefresh(uri(1));
 assert.equal(restricted.own,true);assert.equal(restricted.editable,false);assert.equal(contents,2);
});
test("playlist refresh falls back on ordinary resync errors and respects rate limits",async()=>{
 let metas=0;const fallback=fixture({username:"a",PlaylistAPI:{
   resync:async()=>{throw{status:500};},
   getMetadata:async()=>{metas++;return{name:"Still readable",images:[]};},
   getContents:async()=>({items:[]}),
 }});
 const r=await fallback.playlistRefresh(uri(1));assert.equal(r.name,"Still readable");assert.equal(metas,1);
 let resyncs=0;const limited=fixture({username:"b",PlaylistAPI:{
   resync:async()=>{resyncs++;throw{status:429,headers:{"retry-after":"180"}};},
   getMetadata:async()=>{metas++;return{name:"Must not be read"};},
 }});
 await assert.rejects(limited.playlistRefresh(uri(1)),/wait 180 seconds before refreshing/);
 await assert.rejects(limited.playlistRefresh(uri(1)),/wait 180 seconds before refreshing/);
 assert.equal(resyncs,1);assert.equal(metas,1);
});
