// 本人がこの端末だけで受け取る窓 (§16、ADR 0056)。棚・圏外の写し・静止画依頼とは分離。
const idPattern=/^win_[0-9a-f]{32}$/;
const digest=x=>typeof x==='string'&&/^[0-9a-f]{64}$/.test(x);
const name=x=>typeof x==='string'&&x.trim()&&x.length<=200&&!/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(x);

function parse(ticket,origin,device){
  if(typeof ticket!=='string'||ticket.length>8192)return;
  let a;
  try{a=JSON.parse(ticket)}catch{return}
  if(!Array.isArray(a)||a.length!==8||JSON.stringify(a)!==ticket)return;
  const [label,url,who,project,world,generation,places,scope]=a;
  if(label!=='kai.window.1'||url!==origin||who!==device||!digest(scope)||
    !name(project)||!name(world)||!Number.isSafeInteger(generation)||generation<1||
    !Array.isArray(places)||places.length<1||places.length>8||!places.every(name)||
    new Set(places.map(p=>p.trim())).size!==places.length)return;
  return {project,world,generation,places,scope};
}

export class WindowInbox {
  constructor(relay,{json,no,sha,HEAD,LIMITS,DAY}){
    this.r=relay;
    this.json=json;this.no=no;this.sha=sha;
    this.headers={...HEAD,'content-type':'text/html; charset=utf-8',
      'content-security-policy':"sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"};
    this.limit=LIMITS;this.day=DAY;
    this.verifying=new Set();
    this.tail=Promise.resolve();
    // 不変の番号と時刻は監査用。終了時に名前・本文・ダイジェストを捨てる。
    relay.sql.exec(`CREATE TABLE IF NOT EXISTS inbox(
      id TEXT PRIMARY KEY,device TEXT NOT NULL,origin TEXT NOT NULL,target TEXT NOT NULL,
      state TEXT NOT NULL,created INTEGER NOT NULL,expires INTEGER NOT NULL,
      opened INTEGER,ready INTEGER,closed INTEGER,about TEXT,size INTEGER,digest TEXT)`);
    relay.sql.exec('CREATE TABLE IF NOT EXISTS inbox_parts(id TEXT NOT NULL,n INTEGER NOT NULL,body BLOB NOT NULL,PRIMARY KEY(id,n))');
    relay.sql.exec('CREATE INDEX IF NOT EXISTS inbox_active ON inbox(closed,expires)');
  }
  origin(url){return url.protocol==='https:'?url.origin:null}
  next(){return this.r.one('SELECT MIN(expires) t FROM inbox WHERE closed IS NULL').t}
  expire(t){
    for(const {id,expires} of this.r.all('SELECT id,expires FROM inbox WHERE closed IS NULL AND (expires<=? OR device NOT IN (SELECT id FROM devices))',t))
      this.drop(id,expires<=t?'expired':'unpaired');
  }
  drop(id,state){
    this.r.sql.exec('DELETE FROM inbox_parts WHERE id=?',id);
    this.r.sql.exec('UPDATE inbox SET closed=?,state=?,about=NULL,size=NULL,digest=NULL WHERE id=? AND closed IS NULL',this.r.now(),state,id);
  }
  active(id,origin){
    return this.r.one('SELECT * FROM inbox WHERE id=? AND origin=? AND closed IS NULL AND expires>? AND device IN (SELECT id FROM devices)',id,origin,this.r.now());
  }
  stale(){return this.no(409,'conflict','依頼番号、宛先、期限と送信状態を確認してください')}
  async phone(q,url,device){
    const origin=this.origin(url),r=this.r,m=q.method;
    const [, , ,id,...extra]=url.pathname.split('/');
    const missing=()=>this.no(404,'not_found','この端末で受け取れる窓はありません');
    if(!origin||extra.length||q.headers.has('authorization'))return missing();
    if(m==='GET'&&id===undefined){
      const windows=r.all('SELECT id AS grant_id,state,expires,target,about FROM inbox WHERE device=? AND origin=? AND closed IS NULL AND expires>? ORDER BY created DESC',
        device.id,origin,r.now()).map(({about,...w})=>({...w,...JSON.parse(about)}));
      return this.json({device_id:device.id,windows});
    }
    if(m==='POST'&&(id===undefined||id==='preview')){
      const v=await r.read(q,32768),about=parse(v?.ticket,origin,device.id);
      if(!about)return this.no(400,'invalid_argument','依頼文と端末番号、預かり先を確認してください');
      const target=await this.sha(v.ticket),t=r.now();
      if(!r.one('SELECT id FROM devices WHERE id=?',device.id))return missing();
      if(id==='preview')return this.json({...about,target,device_id:device.id});
      // 発行後の二重押しや通信断による同時の再発行を避ける。
      if(r.one('SELECT id FROM inbox WHERE target=? AND closed IS NULL',target))return this.stale();
      if(r.one('SELECT COUNT(*) n FROM inbox WHERE closed IS NULL').n>=10)
        return this.no(409,'limit_exceeded','受け取り待ちと届いた窓は合わせて10件までです。不要な窓を取り消してください');
      const grant='win_'+crypto.randomUUID().replaceAll('-',''),expires=t+600_000;
      r.sql.exec('INSERT INTO inbox(id,device,origin,target,state,created,expires,about) VALUES(?,?,?,?,?,?,?,?)',
        grant,device.id,origin,target,'approved',t,expires,JSON.stringify(about));
      return this.json({grant_id:grant,target,device_id:device.id,state:'approved',expires});
    }
    const w=idPattern.test(id)&&this.active(id,origin);
    if(!w||w.device!==device.id)return missing();
    if(m==='DELETE'){
      r.ctx.storage.transactionSync(()=>this.drop(id,'cancelled'));
      return this.json({ok:true});
    }
    if(m!=='GET'||w.state!=='ready')return missing();
    let n=0;
    const body=new ReadableStream({pull:c=>{
      const row=this.active(id,origin)&&r.one('SELECT body FROM inbox_parts WHERE id=? AND n=?',id,n++);
      if(row)c.enqueue(new Uint8Array(row.body));else c.close();
    }});
    return new Response(body,{headers:this.headers});
  }
  async pc(q,url,id,n){
    const origin=this.origin(url),r=this.r,m=q.method,limit=this.limit;
    if(!origin||!idPattern.test(id))return this.stale();
    const row=()=>this.active(id,origin),w=row();
    if(!w)return this.stale();
    if(m==='GET'&&n===undefined&&w.state==='approved')
      return this.json({state:w.state,target:w.target,device_id:w.device,expires:w.expires});
    if(m==='PUT'&&n===undefined&&w.state==='approved'){
      const v=await r.read(q);
      if(v?.target!==w.target||v.device_id!==w.device||!digest(v.digest)||!Number.isSafeInteger(v.size)||
         v.size<1||v.size>limit.html||row()?.state!=='approved')return this.stale();
      r.sql.exec('UPDATE inbox SET opened=?,state=?,size=?,digest=? WHERE id=?',r.now(),'open',v.size,v.digest,id);
      return this.json({state:'open'});
    }
    if(w.state!=='open')return this.stale();
    if(m==='PUT'&&/^(0|[1-9]\d?)$/.test(n)){
      const index=Number(n),size=Math.min(limit.chunk,w.size-index*limit.chunk);
      if(size<=0)return this.stale();
      const b=await r.body(q,limit.chunk);
      if(b?.length!==size||row()?.state!=='open'||r.one('SELECT n FROM inbox_parts WHERE id=? AND n=?',id,index))return this.stale();
      r.sql.exec('INSERT INTO inbox_parts VALUES(?,?,?)',id,index,b.buffer);
      return this.json({ok:true});
    }
    if(m!=='POST'||n!=='ready')return this.stale();
    const v=await r.read(q);
    if(!v||Array.isArray(v)||Object.keys(v).length||row()?.state!=='open'||this.verifying.has(id))return this.stale();
    // 別の依頼は拒否せず、最大15 MiB を1件ずつ確保。順番待ち・照合中の取消も再確認。
    this.verifying.add(id);
    const previous=this.tail;
    let release;
    this.tail=new Promise(resolve=>{release=resolve});
    try{
      await previous;
      if(row()?.state!=='open')return this.stale();
      const all=new Uint8Array(w.size);
      for(let at=0;at<w.size;at+=limit.chunk){
        const b=r.one('SELECT body FROM inbox_parts WHERE id=? AND n=?',id,at/limit.chunk);
        if(!b)return this.stale();
        const part=new Uint8Array(b.body);
        if(part.length!==Math.min(limit.chunk,w.size-at))return this.stale();
        all.set(part,at);
      }
      const h=await this.sha(all);
      if(row()?.state!=='open')return this.stale();
      if(h!==w.digest){
        r.ctx.storage.transactionSync(()=>this.drop(id,'mismatch'));
        return this.stale();
      }
      const t=r.now();
      r.sql.exec('UPDATE inbox SET state=?,ready=?,expires=? WHERE id=?','ready',t,t+this.day,id);
      return this.json({state:'ready'});
    }finally{this.verifying.delete(id);release()}
  }
}
