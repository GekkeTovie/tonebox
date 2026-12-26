// No real Spotify client, account, media or network. Run: node --test docs/test-playlist-image.cjs
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const helper=fs.readFileSync(path.join(__dirname,'../src/bridge.js'),'utf8');
const uri='spotify:playlist:mine';
const jpeg=Buffer.from([0xFF,0xD8,0xFF,0xD9]);
function fixture(platform,extra={}){
  const Spicetify={Platform:{username:'me',...platform},Player:{},...extra};
  const ctx={window:{},Spicetify,atob:globalThis.atob,Blob:globalThis.Blob,Uint8Array};
  vm.runInNewContext(helper,ctx);
  return ctx.window.__tonebox;
}
test('an own playlist image is uploaded as JPEG and registered through updateDetails',async()=>{
  const calls=[];
  const api=fixture({
    PlaylistAPI:{
      getMetadata:async u=>{calls.push(['meta',u]);return {isOwnedBySelf:true,canEditMetadata:true};},
      uploadImage:async blob=>{calls.push(['upload',blob.type,blob.size]);return 'upload-token';},
      updateDetails:async(u,details)=>{calls.push(['update',u,details]);},
    },
  });
  assert.equal(await api.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),'updated');
  assert.deepEqual(JSON.parse(JSON.stringify(calls)),[
    ['meta',uri],
    ['upload','image/jpeg',4],
    ['update',uri,{imageUploadToken:'upload-token'}],
  ]);
});
test('a matching owner username is enough without isOwnedBySelf',async()=>{
  let uploaded=0;
  const api=fixture({PlaylistAPI:{
    getMetadata:async()=>({owner:{username:'me'}}),
    uploadImage:async()=>{uploaded++;return 'token';},
    updateDetails:async()=>{},
  }});
  assert.equal(await api.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),'updated');
  assert.equal(uploaded,1);
});
test('playlists that are not owned or cannot be edited are refused before uploading',async()=>{
  for (const meta of [
    {isOwnedBySelf:false,owner:{username:'someone-else'}},
    {isOwnedBySelf:true,canEditMetadata:false},
  ]) {
    let uploaded=0;
    const api=fixture({PlaylistAPI:{
      getMetadata:async()=>meta,
      uploadImage:async()=>{uploaded++;return 'token';},
      updateDetails:async()=>{},
    }});
    await assert.rejects(api.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),/you can only change the image of a playlist you own/);
    assert.equal(uploaded,0);
  }
  let uploaded=0;
  const missing=fixture({PlaylistAPI:{
    getMetadata:async()=>null,
    uploadImage:async()=>{uploaded++;return 'token';},
    updateDetails:async()=>{},
  }});
  await assert.rejects(missing.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),/Spotify could not find this playlist/);
  assert.equal(uploaded,0);
});
test('Spotify refusals and rate limits become clear English errors',async()=>{
  const lookupRefused=fixture({PlaylistAPI:{
    getMetadata:async()=>{throw {status:403};},
    uploadImage:async()=>{throw new Error('must not upload');},
    updateDetails:async()=>{},
  }});
  await assert.rejects(lookupRefused.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),/Spotify did not allow this change/);
  const lookupDown=fixture({PlaylistAPI:{
    getMetadata:async()=>{throw {status:500,message:'server error'};},
    uploadImage:async()=>{throw new Error('must not upload');},
    updateDetails:async()=>{},
  }});
  await assert.rejects(lookupDown.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),/Spotify playlist lookup failed: server error/);
  const refused=fixture({PlaylistAPI:{
    getMetadata:async()=>({isOwnedBySelf:true}),
    uploadImage:async()=>{throw {status:403};},
    updateDetails:async()=>{},
  }});
  await assert.rejects(refused.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),/Spotify did not allow this change/);
  let updated=0;
  const limited=fixture({PlaylistAPI:{
    getMetadata:async()=>({isOwnedBySelf:true}),
    uploadImage:async()=>'token',
    updateDetails:async()=>{updated++;throw {status:429};},
  }});
  await assert.rejects(limited.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),/rate-limiting changes; try again later/);
  assert.equal(updated,1);
});
test('invalid input and a missing Spotify image API are refused without network calls',async()=>{
  let called=0;
  const api=fixture({PlaylistAPI:{
    getMetadata:async()=>{called++;return {isOwnedBySelf:true};},
    uploadImage:async()=>'token',
    updateDetails:async()=>{called++;},
  }});
  await assert.rejects(api.cmd('uploadPlaylistImage',{uri:'spotify:album:a',image:jpeg.toString('base64')}),/not a playlist/);
  await assert.rejects(api.cmd('uploadPlaylistImage',{uri,image:''}),/image data is not valid/);
  await assert.rejects(api.cmd('uploadPlaylistImage',{uri,image:'***'}),/image data is not valid/);
  assert.equal(called,0);
  const old=fixture({PlaylistAPI:{getMetadata:async()=>({isOwnedBySelf:true}),updateDetails:async()=>{}}});
  await assert.rejects(old.cmd('uploadPlaylistImage',{uri,image:jpeg.toString('base64')}),/this Spotify version cannot change playlist images/);
});
test('removing an own playlist photo clears the picture through updateDetails',async()=>{
  const calls=[];
  const api=fixture({PlaylistAPI:{
    getMetadata:async u=>{calls.push(['meta',u]);return {isOwnedBySelf:true,canEditMetadata:true,images:[{url:'spotify:image:custom'}]};},
    uploadImage:async()=>{calls.push(['upload']);return 'must-not-run';},
    updateDetails:async(u,details)=>{calls.push(['update',u,details]);},
  }});
  assert.equal(await api.cmd('removePlaylistImage',{uri}),'removed');
  assert.deepEqual(JSON.parse(JSON.stringify(calls)),[
    ['meta',uri],
    ['update',uri,{imageUploadToken:null}],
  ]);
});
test('editing playlist details updates only changed fields through updateDetails',async()=>{
  const calls=[];
  const api=fixture({PlaylistAPI:{
    getMetadata:async u=>{calls.push(['meta',u]);return {isOwnedBySelf:true,canEditMetadata:true};},
    updateDetails:async(u,details)=>{calls.push(['update',u,details]);},
  }});
  assert.equal(await api.cmd('editPlaylistDetails',{uri,name:'  New name  ',description:'  New description  '}),'updated');
  assert.deepEqual(JSON.parse(JSON.stringify(calls)),[
    ['meta',uri],
    ['update',uri,{name:'New name',description:'New description'}],
  ]);
});
test('changing playlist visibility uses RootlistAPI.setPublishedState only when requested',async()=>{
  const calls=[];
  const api=fixture({
    PlaylistAPI:{
      getMetadata:async u=>{calls.push(['meta',u]);return {isOwnedBySelf:true};},
      updateDetails:async(u,details)=>{calls.push(['update',u,details]);},
    },
    RootlistAPI:{setPublishedState:async(u,state)=>{calls.push(['publish',u,state]);}},
  });
  assert.equal(await api.cmd('editPlaylistDetails',{uri,published:false}),'updated');
  assert.equal(await api.cmd('editPlaylistDetails',{uri,name:'Fresh',published:true}),'updated');
  assert.deepEqual(JSON.parse(JSON.stringify(calls)),[
    ['meta',uri],
    ['publish',uri,false],
    ['meta',uri],
    ['update',uri,{name:'Fresh'}],
    ['publish',uri,true],
  ]);
});
test('playlist details checks ownership, empty names, visibility API and Spotify refusals',async()=>{
  for (const meta of [
    {isOwnedBySelf:false,owner:{username:'someone-else'}},
    {isOwnedBySelf:true,canEditMetadata:false},
  ]) {
    let changed=0;
    const api=fixture({PlaylistAPI:{getMetadata:async()=>meta,updateDetails:async()=>{changed++;}},RootlistAPI:{setPublishedState:async()=>{changed++;}}});
    await assert.rejects(api.cmd('editPlaylistDetails',{uri,name:'Nope',published:false}),/you can only change the details of a playlist you own/);
    assert.equal(changed,0);
  }
  let changed=0;
  const empty=fixture({PlaylistAPI:{getMetadata:async()=>({isOwnedBySelf:true}),updateDetails:async()=>{changed++;}}});
  await assert.rejects(empty.cmd('editPlaylistDetails',{uri,name:'   '}),/A playlist needs a name/);
  assert.equal(changed,0);
  const missingVisibility=fixture({PlaylistAPI:{getMetadata:async()=>({isOwnedBySelf:true}),updateDetails:async()=>{changed++;}}});
  await assert.rejects(missingVisibility.cmd('editPlaylistDetails',{uri,published:false}),/this Spotify version cannot edit playlist details/);
  assert.equal(changed,0);
  const limited=fixture({PlaylistAPI:{getMetadata:async()=>({isOwnedBySelf:true}),updateDetails:async()=>{throw {status:429};}}});
  await assert.rejects(limited.cmd('editPlaylistDetails',{uri,name:'Fresh'}),/rate-limiting changes; try again later/);
  const refused=fixture({PlaylistAPI:{getMetadata:async()=>({isOwnedBySelf:true}),updateDetails:async()=>{}},RootlistAPI:{setPublishedState:async()=>{throw {status:403};}}});
  await assert.rejects(refused.cmd('editPlaylistDetails',{uri,published:true}),/Spotify did not allow this change/);
});
test('playlist photo removal checks ownership and maps Spotify refusals',async()=>{
  for (const meta of [
    {isOwnedBySelf:false,owner:{username:'someone-else'}},
    {isOwnedBySelf:true,canEditMetadata:false},
  ]) {
    let updated=0;
    const api=fixture({PlaylistAPI:{
      getMetadata:async()=>meta,
      updateDetails:async()=>{updated++;},
    }});
    await assert.rejects(api.cmd('removePlaylistImage',{uri}),/you can only change the image of a playlist you own/);
    assert.equal(updated,0);
  }
  const limited=fixture({PlaylistAPI:{
    getMetadata:async()=>({isOwnedBySelf:true,canEditMetadata:true}),
    updateDetails:async()=>{throw {status:429};},
  }});
  await assert.rejects(limited.cmd('removePlaylistImage',{uri}),/rate-limiting changes; try again later/);
  const refused=fixture({PlaylistAPI:{
    getMetadata:async()=>({isOwnedBySelf:true,canEditMetadata:true}),
    updateDetails:async()=>{throw {status:403};},
  }});
  await assert.rejects(refused.cmd('removePlaylistImage',{uri}),/Spotify did not allow this change/);
  let called=0;
  const old=fixture({PlaylistAPI:{getMetadata:async()=>{called++;return {isOwnedBySelf:true};}}});
  await assert.rejects(old.cmd('removePlaylistImage',{uri}),/this Spotify version cannot change playlist images/);
  assert.equal(called,0);
  const bad=fixture({PlaylistAPI:{getMetadata:async()=>{called++;return {isOwnedBySelf:true};},updateDetails:async()=>{called++;}}});
  await assert.rejects(bad.cmd('removePlaylistImage',{uri:'spotify:album:a'}),/not a playlist/);
  assert.equal(called,0);
});
