// 界のレビューの通り道。中身を作らず、頼まれた版と返事を期限まで預かるだけ (docs/contracts/CONTRACTS.md §9)
import {page} from './page.mjs';
import {icon} from './icon.mjs';

const MB=1024*1024,DAY=86400_000;
export const LIMITS={html:15*MB,chunk:MB,total:200*MB,days:30,replies:200,reply:256*1024,replyDays:90,codeMs:600_000,tries:10,devices:10,deviceDays:180};
const CSP="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const HEAD={'cache-control':'no-store','x-robots-tag':'noindex, nofollow','x-content-type-options':'nosniff','referrer-policy':'no-referrer','content-security-policy':CSP};
const json=(v,status=200,more)=>new Response(JSON.stringify(v),{status,headers:{...HEAD,'content-type':'application/json; charset=utf-8',...more}});
const html=(v,status=200)=>new Response(v,{status,headers:{...HEAD,'content-type':'text/html; charset=utf-8'}});
const no=(status,code,message)=>json({error:{code,message}},status);
const hex=b=>[...new Uint8Array(b)].map(x=>x.toString(16).padStart(2,'0')).join('');
const sha=async s=>hex(await crypto.subtle.digest('SHA-256',typeof s==='string'?new TextEncoder().encode(s):s));
const HASH=/^[0-9a-f]{64}$/,ID=/^shr_[0-9a-f]{32}$/;
const whole=(v,lo,hi)=>Number.isSafeInteger(v)&&v>=lo&&v<=hi;
const text=(v,n)=>typeof v==='string'&&v.length>0&&v.length<=n;

export default {
  // 上限より大きい要求は、預かる場所を起こす前に断る
  async fetch(request,env){
    if(Number(request.headers.get('content-length')||0)>LIMITS.chunk)return no(413,'limit_exceeded','要求が大きすぎます');
    if(!HASH.test(env.PC_KEY_HASH||''))return no(503,'unavailable','PC の鍵がまだ設定されていません');
    return env.RELAY.get(env.RELAY.idFromName('main')).fetch(request);
  }
};

export class Relay {
  constructor(ctx,env){
    this.ctx=ctx;this.env=env;this.sql=ctx.storage.sql;this.now=()=>Date.now();
    this.sql.exec(`CREATE TABLE IF NOT EXISTS reviews(id TEXT PRIMARY KEY,digest TEXT NOT NULL,title TEXT NOT NULL,size INTEGER NOT NULL,created INTEGER NOT NULL,expires INTEGER NOT NULL,state TEXT NOT NULL)`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS chunks(review TEXT NOT NULL,n INTEGER NOT NULL,body BLOB NOT NULL,PRIMARY KEY(review,n))`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS replies(id TEXT PRIMARY KEY,review TEXT NOT NULL,body TEXT NOT NULL,at INTEGER NOT NULL)`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS devices(id TEXT PRIMARY KEY,hash TEXT NOT NULL UNIQUE,name TEXT NOT NULL,created INTEGER NOT NULL,seen INTEGER NOT NULL)`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS code(one INTEGER PRIMARY KEY CHECK(one=1),hash TEXT NOT NULL,expires INTEGER NOT NULL,tries INTEGER NOT NULL)`);
  }
  all(q,...a){return this.sql.exec(q,...a).toArray()}
  one(q,...a){return this.all(q,...a)[0]}

  // 期限が来たものを消し、次に消す時刻を予約する
  async sweep(){
    const t=this.now();
    this.ctx.storage.transactionSync(()=>{
      this.sql.exec(`DELETE FROM chunks WHERE review IN (SELECT id FROM reviews WHERE expires<=?)`,t);
      // 取り消した印は残す。消すと、同じ依頼の送り直しで復活してしまう
      this.sql.exec(`DELETE FROM reviews WHERE expires<=? AND state!='revoked'`,t);
      this.sql.exec(`DELETE FROM code WHERE expires<=?`,t);
      this.sql.exec(`DELETE FROM replies WHERE at<=?`,t-LIMITS.replyDays*DAY);
      this.sql.exec(`DELETE FROM devices WHERE seen<=?`,t-LIMITS.deviceDays*DAY);
    });
    const next=[this.one(`SELECT MIN(expires) t FROM reviews WHERE state!='revoked'`).t,this.one(`SELECT MIN(expires) t FROM code`).t].filter(x=>x!=null);
    const oldest=this.one(`SELECT MIN(at) t FROM replies`).t;if(oldest!=null)next.push(oldest+LIMITS.replyDays*DAY);
    const at=next.length?Math.min(...next):null;
    if(at!==await this.ctx.storage.getAlarm())at===null?await this.ctx.storage.deleteAlarm():await this.ctx.storage.setAlarm(at);
  }
  async alarm(){await this.sweep()}

  async fetch(request){
    try{
      await this.sweep();
      const res=await this.route(request,new URL(request.url));
      if(request.method!=='GET')await this.sweep();
      return res;
    }catch{return no(500,'internal','処理に失敗しました')}
  }

  async route(q,url){
    const path=url.pathname,m=q.method;
    if(path.startsWith('/api/pc/'))return await this.isPc(q)?this.pc(q,m,path.slice(8).split('/')):no(401,'unauthorized','PC の鍵が違います');
    // iOS はホーム画面へ追加するとき、Cookie を付けずに取りに来ることがある。中身は公開してよい絵だけ
    if(m==='GET'&&path==='/icon.png')return new Response(icon,{headers:{...HEAD,'cache-control':'public, max-age=86400','content-type':'image/png'}});
    // 値を変える要求は、同じ生成元のページからだけ
    if(m!=='GET'&&q.headers.get('origin')!==url.origin)return no(403,'forbidden','別の場所からの要求は受けません');
    if(m==='POST'&&path==='/api/pair')return this.pair(q);
    const device=await this.device(q);
    // 未登録の相手には、その版があるかどうかも教えない
    if(!device)return m==='GET'&&(path==='/'||path.startsWith('/r/'))?html(page('pair'),401):no(401,'unauthorized','この端末は登録されていません');
    if(m==='GET'&&path==='/')return html(page('list',this.all(`SELECT id,title,expires FROM reviews WHERE state='ready' ORDER BY created DESC`)));
    const [,r,id,tail,...rest]=path.split('/');
    if(r!=='r'||!ID.test(id)||rest.length)return no(404,'not_found','ありません');
    const row=this.one(`SELECT * FROM reviews WHERE id=? AND state='ready'`,id);
    if(m==='GET'&&tail===undefined)return row?this.serve(row):html(page('gone'),404);
    if(m==='POST'&&tail==='reply')return row?this.reply(q,id):no(410,'gone','このレビューは期限が切れたか、取り消されました');
    return no(404,'not_found','ありません');
  }

  async isPc(q){
    const key=/^Bearer ([0-9a-f]{64})$/.exec(q.headers.get('authorization')||'')?.[1];
    return !!key&&await sha(key)===this.env.PC_KEY_HASH;
  }
  async device(q){
    const secret=/(?:^|;\s*)__Host-kai=([0-9a-f]{64})(?:;|$)/.exec(q.headers.get('cookie')||'')?.[1];
    const d=secret&&this.one(`SELECT * FROM devices WHERE hash=?`,await sha(secret));
    if(d&&this.now()-d.seen>3600_000)this.sql.exec(`UPDATE devices SET seen=? WHERE id=?`,this.now(),d.id);
    return d;
  }

  serve(row){
    let n=0;const next=()=>this.one(`SELECT body FROM chunks WHERE review=? AND n=?`,row.id,n++)?.body;
    // 1 MB ずつ読み、全体をメモリーに載せない
    const body=new ReadableStream({pull(c){const b=next();b?c.enqueue(new Uint8Array(b)):c.close()}});
    return html(body);
  }

  // 上限を超えたら、読むのをやめて null を返す
  async body(q,max){
    if(!q.body)return new Uint8Array();
    const parts=[];let n=0;
    for await(const b of q.body){n+=b.length;if(n>max)return null;parts.push(b)}
    const o=new Uint8Array(n);let at=0;for(const b of parts){o.set(b,at);at+=b.length}return o;
  }
  async read(q,max=4096){
    if(!/^application\/json\b/.test(q.headers.get('content-type')||''))return;
    try{const v=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(await this.body(q,max)));return v&&typeof v==='object'?v:undefined}catch{}
  }

  // ---- iPhone ----
  async pair(q){
    const v=await this.read(q),bad=no(403,'bad_code','コードが違うか、期限が切れています。PC の界で新しいコードを出してください');
    const code=typeof v?.code==='string'?v.code.toUpperCase().replace(/[^0-9A-Z]/g,''):'';
    const hash=await sha(code),secret=hex(crypto.getRandomValues(new Uint8Array(32))),mine=await sha(secret),t=this.now();
    // ここから先は待たないので、同じコードが同時に 2 度使われることはない
    const c=this.one(`SELECT * FROM code WHERE one=1 AND expires>?`,t);
    if(!c)return bad;
    if(c.hash!==hash){
      if(c.tries+1>=LIMITS.tries)this.sql.exec(`DELETE FROM code`);else this.sql.exec(`UPDATE code SET tries=tries+1`);
      return bad}
    if(this.one(`SELECT COUNT(*) n FROM devices`).n>=LIMITS.devices)return no(409,'limit_exceeded','登録できる端末は 10 台までです。PC の界で使わない端末を外してください');
    this.sql.exec(`DELETE FROM code`);
    this.sql.exec(`INSERT INTO devices VALUES(?,?,?,?,?)`,'dev_'+mine.slice(0,32),mine,text(v.name,40)?v.name:'スマホ',t,t);
    return json({ok:true},200,{'set-cookie':`__Host-kai=${secret}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=${LIMITS.deviceDays*86400}`});
  }
  async reply(q,review){
    const v=await this.read(q,LIMITS.reply);
    // 詳しい検査は、版と形を知っている PC がする
    if(v?.format!=='kai.review'||!text(v.revision_id,80)||!Array.isArray(v.comments))return no(400,'invalid_argument','返事の形が正しくありません');
    const body=JSON.stringify(v),id='rpl_'+(await sha(body)).slice(0,32);
    if(!this.one(`SELECT id FROM replies WHERE id=?`,id)){
      if(this.one(`SELECT COUNT(*) n FROM replies`).n>=LIMITS.replies)return no(409,'limit_exceeded','PC がまだ受け取っていない返事が多すぎます。返事をコピーして送ってください');
      this.sql.exec(`INSERT INTO replies VALUES(?,?,?,?)`,id,review,body,this.now());
    }
    return json({ok:true});
  }

  // ---- PC ----
  async pc(q,m,[what,id,n,...rest]){
    if(rest.length)return no(404,'not_found','ありません');
    const key=[m,what,id===undefined?'':'id',n===undefined?'':/^\d+$/.test(n)?'n':n].filter(Boolean).join(' ');
    if(what==='reviews'&&id!==undefined&&!ID.test(id))return no(400,'invalid_argument','ID の形が正しくありません');
    switch(key){
      case 'GET state':return json({reviews:this.all(`SELECT id,title,size,created,expires,state FROM reviews WHERE state!='revoked' ORDER BY created DESC`),devices:this.all(`SELECT id,name,created,seen FROM devices ORDER BY created`),replies:this.one(`SELECT COUNT(*) n FROM replies`).n});
      case 'PUT reviews id':return this.open(await this.read(q),id);
      case 'PUT reviews id n':return this.chunk(q,id,Number(n));
      case 'POST reviews id ready':return this.ready(id);
      case 'DELETE reviews id':
        this.ctx.storage.transactionSync(()=>{this.sql.exec(`DELETE FROM chunks WHERE review=?`,id);this.sql.exec(`UPDATE reviews SET state='revoked',title='' WHERE id=?`,id)});
        return json({ok:true});
      case 'GET replies id':{
        // 応答が大きくなりすぎないよう、1 回に渡す量を区切る。id は前回の続きの番号
        const out=[];let size=0,next=0;if(!/^\d{1,15}$/.test(id))break;
        for(const r of this.sql.exec(`SELECT rowid n,id,review,body,at FROM replies WHERE rowid>? ORDER BY rowid`,Number(id))){size+=new TextEncoder().encode(r.body).length;if(out.length&&size>LIMITS.reply)break;out.push(r);next=r.n}
        return json({replies:out,next})}
      case 'DELETE replies id':this.sql.exec(`DELETE FROM replies WHERE id=?`,id);return json({ok:true});
      case 'PUT code':{const v=await this.read(q);if(!HASH.test(v?.hash))return no(400,'invalid_argument','コードの形が正しくありません');
        const expires=this.now()+LIMITS.codeMs;this.sql.exec(`INSERT OR REPLACE INTO code VALUES(1,?,?,0)`,v.hash,expires);return json({expires})}
      case 'DELETE devices id':this.sql.exec(`DELETE FROM devices WHERE id=?`,id);return json({ok:true});
    }
    return no(404,'not_found','ありません');
  }
  open(v,id){
    if(!v||!HASH.test(v.digest)||!text(v.title,200)||!whole(v.size,1,LIMITS.html)||!whole(v.days,1,LIMITS.days))return no(400,'invalid_argument','送る内容の説明が正しくありません');
    const old=this.one(`SELECT * FROM reviews WHERE id=?`,id);
    if(old){
      if(old.state==='revoked')return no(410,'gone','取り消したレビューです。送り直すときは、新しい依頼にしてください');
      return old.digest===v.digest&&old.size===v.size?json({state:old.state,expires:old.expires}):no(409,'conflict','同じ ID で違う内容が送られています')}
    if(this.one(`SELECT COALESCE(SUM(size),0) n FROM reviews WHERE state!='revoked'`).n+v.size>LIMITS.total)return no(409,'limit_exceeded','預けている量が上限の 200 MB を超えます。使わないレビューを取り消してください');
    const t=this.now(),expires=t+v.days*DAY;
    this.sql.exec(`INSERT INTO reviews VALUES(?,?,?,?,?,?,'open')`,id,v.digest,v.title,v.size,t,expires);
    return json({state:'open',expires});
  }
  async chunk(q,id,n){
    const row=()=>this.one(`SELECT * FROM reviews WHERE id=? AND state='open'`,id),r=row();
    if(!r||n>=Math.ceil(r.size/LIMITS.chunk))return no(409,'conflict','受け付けていない部分です');
    const b=await this.body(q,LIMITS.chunk),want=Math.min(LIMITS.chunk,r.size-n*LIMITS.chunk);
    if(b?.length!==want)return no(400,'invalid_argument','部分の大きさが違います');
    // 本文を読んでいる間に取り消されていないか
    if(!row())return no(409,'conflict','受け付けていない部分です');
    this.sql.exec(`INSERT OR REPLACE INTO chunks VALUES(?,?,?)`,id,n,b.buffer);
    return json({ok:true});
  }
  ready(id){
    const r=this.one(`SELECT * FROM reviews WHERE id=? AND state!='revoked'`,id);
    if(!r)return no(410,'gone','取り消したか、期限が切れたレビューです');
    if(this.one(`SELECT COALESCE(SUM(LENGTH(body)),0) n FROM chunks WHERE review=?`,id).n!==r.size)return no(409,'conflict','まだ全部届いていません');
    this.sql.exec(`UPDATE reviews SET state='ready' WHERE id=?`,id);
    return json({state:'ready',expires:r.expires});
  }
}
