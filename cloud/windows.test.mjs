// node --test cloud/windows.test.mjs. Synthetic cookies, in-memory SQLite. No sockets.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {createHash} from 'node:crypto';
import worker,{Relay,LIMITS} from './worker.mjs';

const sha=data=>createHash('sha256').update(data).digest('hex');
const origin='https://kai.test',url='/api/windows',key=sha('fake-key');
const h={'content-type':'application/json',origin},pc={...h,authorization:'Bearer '+key};
const body='test payload';
function rig(t){
  const db=new DatabaseSync(':memory:');
  t.after(()=>db.close());
  let when,now=Date.now();
  const storage={
    sql:{exec(q,...args){
      const s=db.prepare(q),a=args.map(b=>b instanceof ArrayBuffer?new Uint8Array(b):b);
      const rows=/^\s*SELECT/i.test(q)?s.all(...a):(s.run(...a),[]);
      return {toArray:()=>rows,[Symbol.iterator]:()=>rows[Symbol.iterator]()};
    }},
    transactionSync(f){db.exec('BEGIN');try{const x=f();db.exec('COMMIT');return x}catch(e){db.exec('ROLLBACK');throw e}},
    async getAlarm(){return when},async setAlarm(t){when=t},async deleteAlarm(){when=null},
  };
  const env={PC_KEY_HASH:sha(key)},r=new Relay({storage},env);
  r.now=()=>now;
  env.RELAY={idFromName:x=>x,get:()=>r};
  const request=async(method,path,headers,data,status=200,base=origin)=>{
    const b=method==='GET'?undefined:data instanceof Uint8Array?data:JSON.stringify(data??{});
    const resp=await worker.fetch(new Request(base+path,{method,headers,body:b}),env);
    assert.equal(resp.status,status,path);
    return resp;
  };
  const pair=async(name)=>{
    await request('PUT','/api/pc/code',pc,{hash:sha('ABCD1234')});
    const res=await request('POST','/api/pair',h,{name,code:'ABCD1234'});
    const headers={...h,cookie:res.headers.get('set-cookie').split(';')[0]};
    const {device_id}=await (await request('GET',url,headers)).json();
    return {headers,device_id};
  };
  const approve=async({headers,device_id},label='峰')=>{
    const ticket=JSON.stringify(['kai.window.1',origin,device_id,'研究',label,7,['前','横'],sha('scope')]);
    const target=sha(ticket),v=await (await request('POST',url+'/preview',headers,{ticket})).json();
    assert.deepEqual(v,{target,device_id,project:'研究',world:label,generation:7,places:['前','横'],scope:sha('scope')});
    assert.equal(r.one('SELECT COUNT(*) n FROM inbox WHERE target=? AND closed IS NULL',target).n,0);
    const {grant_id:id,expires}=await (await request('POST',url,headers,{ticket})).json();
    assert.match(id,/^win_[0-9a-f]{32}$/);
    assert.equal(expires,now+600000);
    return {id,path:'/api/pc/windows/'+id,view:url+'/'+id,ticket,start:{target,device_id,digest:sha(body),size:body.length}};
  };
  const advance=async(ms)=>{now+=ms;if(when!=null&&when<=now){when=null;await r.alarm()}};
  return {request,pair,approve,advance,r};
}

test('only current device and matching origin can request a window',async t=>{
  const {request,pair,approve}=rig(t);
  const a=await pair('A'),b=await pair('B');
  const {ticket,path,view}=await approve(a);
  for(const [who,status] of [[pc,401],[b.headers,400],[a.headers,409],[{...a.headers,origin:'https://other.test'},403]])
    await request('POST',url,who,{ticket},status);
  await request('POST',url+'/',a.headers,{ticket},404);
  await request('POST',url,{...a.headers,origin:'http://kai.test'},{ticket},404,'http://kai.test');
  for(const [i,value] of [[0,'kai.window.2'],[1,'https://other.test'],[2,b.device_id],[3,'\u202et'],[4,''],[5,-1],[6,[]],[6,['前',' 前　']],[6,Array(9).fill('x')],[7,['a'.repeat(64)]]]){
    const v=JSON.parse(ticket);v[i]=value;
    await request('POST',url,a.headers,{ticket:JSON.stringify(v)},400);
  }
  await request('GET',path,a.headers,null,401);
  await request('GET',path,pc,null,409,'https://other.test');
  await request('DELETE',view,b.headers,null,404);
  await request('GET',view,a.headers,null,404);
  assert.deepEqual((await (await request('GET',url,b.headers)).json()).windows,[]);
});

test('one start, complete digest, one device only, alarm removes bytes after 24h',async t=>{
  const {request,pair,approve,advance,r}=rig(t);
  const a=await pair('A'),b=await pair('B'),{id,path,view,start}=await approve(a);
  const bytes=new Uint8Array(LIMITS.chunk+4).fill(65);
  const data={...start,digest:sha(bytes),size:bytes.length};
  for(const bad of [{target:sha('other')},{device_id:b.device_id},{size:0},{size:LIMITS.html+1},{digest:[sha(bytes)]}])
    await request('PUT',path,pc,{...data,...bad},409);
  const info=await (await request('GET',path,pc)).json();
  assert.equal(info.target,start.target);
  assert.equal(info.state,'approved');
  assert.equal(info.device_id,a.device_id);
  await request('PUT',path,pc,data);
  await request('PUT',path,pc,data,409);
  await request('GET',path,pc,null,409);
  await request('PUT',path+'/2',pc,bytes.subarray(-4),409);
  await request('PUT',path+'/1',pc,bytes.subarray(-3),409);
  await request('PUT',path+'/1',pc,bytes.subarray(-4));
  await request('PUT',path+'/1',pc,bytes.subarray(-4),409);
  await request('POST',path+'/ready',pc,{},409);
  await request('PUT',path+'/0',pc,bytes.subarray(0,LIMITS.chunk));
  await advance(590000);
  await request('POST',path+'/ready',pc,{});
  await request('POST',path+'/ready',pc,{},409);
  await request('PUT',path,pc,data,409);
  await request('GET',view,b.headers,null,404);
  const page=await request('GET',view,a.headers);
  assert.equal(page.headers.get('cache-control'),'no-store');
  assert.match(page.headers.get('content-security-policy'),/sandbox allow-scripts;/);
  assert.deepEqual(new Uint8Array(await page.arrayBuffer()),bytes);
  assert.doesNotMatch(await (await request('GET','/api/shelf',a.headers)).text(),/win_/);
  await advance(86400000);
  assert.equal(r.one('SELECT COUNT(*) n FROM inbox_parts').n,0);
  const audit=r.one('SELECT * FROM inbox WHERE id=?',id);
  assert.equal(audit.state,'expired');assert.equal(audit.about,null);
  assert.equal(audit.target,data.target);assert.ok(audit.ready&&audit.opened&&audit.closed);
  await request('GET',view,a.headers,null,404);
});

test('queue independent devices, reject duplicate and recheck cancellation after waiting',async t=>{
  const {request,pair,approve,r}=rig(t);
  const a=await pair('A'),b=await pair('B');
  const first=await approve(a),second=await approve(b),third=await approve(b,'谷');
  for(const {path,start} of [first,second,third]){
    await request('PUT',path,pc,start);
    await request('PUT',path+'/0',pc,new TextEncoder().encode(body));
  }
  const hashing=Promise.withResolvers(),resume=Promise.withResolvers();
  let count=0;
  r.inbox.sha=async bytes=>{
    count++;
    if(count===1){hashing.resolve();await resume.promise}
    return sha(bytes);
  };
  const finish=({path},status=200)=>request('POST',path+'/ready',pc,{},status);
  const one=finish(first);
  await hashing.promise;
  const two=finish(second),three=finish(third,409);
  const done=Promise.all([one,two,three,finish(first,409)]);
  await new Promise(resolve=>setImmediate(resolve));
  await request('DELETE',third.view,b.headers);
  resume.resolve();
  await done;
  assert.equal(count,2);
  await request('GET',first.view,a.headers);
  await request('GET',second.view,b.headers);
  await request('GET',third.view,b.headers,null,404);
});

for(const failure of ['expired','mismatch','cancelled','unpaired','revoke','reading','hashing','ready']){
  test('discard pending bytes on '+failure,async t=>{
    const {request,pair,approve,advance,r}=rig(t);
    const a=await pair('A'),{id,path,view,start}=await approve(a);
    await request('PUT',path,pc,start);
    const cancel=()=>request('DELETE',view,a.headers);
    if(failure==='reading'){
      const read=r.body.bind(r);
      r.body=async(...args)=>{const data=await read(...args);await cancel();return data};
    }
    const buf=new TextEncoder().encode(failure==='mismatch'?body.toUpperCase():body);
    await request('PUT',path+'/0',pc,buf,failure==='reading'?409:200);
    if(failure==='expired')await advance(600000);
    if(failure==='cancelled')await cancel();
    if(failure==='unpaired')await request('DELETE','/api/device',a.headers);
    if(failure==='revoke')await request('DELETE','/api/pc/devices/'+a.device_id,pc);
    if(failure==='hashing')r.inbox.sha=async b=>{await cancel();return sha(b)};
    if(failure==='ready'){await request('POST',path+'/ready',pc,{});await cancel()}
    await request('POST',path+'/ready',pc,{},409);
    await request('GET',view,a.headers,null,['unpaired','revoke'].includes(failure)?401:404);
    assert.equal(r.one('SELECT COUNT(*) n FROM inbox_parts').n,0);
    assert.equal(r.one('SELECT about FROM inbox WHERE id=?',id).about,null);
  });
}
