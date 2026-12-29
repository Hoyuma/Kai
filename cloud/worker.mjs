// 界のスマホへの預かり先。中身を作らず、レビュー・返事 (docs/contracts/CONTRACTS.md §9)・棚の写し (§13)・依頼 (§19) を預かるだけ
import {page} from './page.mjs';
import {icon} from './icon.mjs';
import {sw} from './sw.mjs';
import {WindowInbox} from './windows.mjs';

const MB=1024*1024,DAY=86400_000;
export const LIMITS={html:15*MB,chunk:MB,total:200*MB,days:30,replies:200,reply:256*1024,replyDays:90,codeMs:600_000,tries:10,devices:10,deviceDays:180,
  shelf:200,places:8,shelfTotal:2_000_000_000,cover:MB,openMs:DAY,group:40,retryMs:600_000,
  asks:10,askRows:500,askDays:30,awayMs:100_000,pcDays:7};
const CSP="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const HEAD={'cache-control':'no-store','x-robots-tag':'noindex, nofollow','x-content-type-options':'nosniff','referrer-policy':'no-referrer','content-security-policy':CSP};
const json=(v,status=200,more)=>new Response(JSON.stringify(v),{status,headers:{...HEAD,'content-type':'application/json; charset=utf-8',...more}});
const html=(v,status=200)=>new Response(v,{status,headers:{...HEAD,'content-type':'text/html; charset=utf-8'}});
const no=(status,code,message)=>json({error:{code,message}},status);
const hex=b=>[...new Uint8Array(b)].map(x=>x.toString(16).padStart(2,'0')).join('');
const sha=async s=>hex(await crypto.subtle.digest('SHA-256',typeof s==='string'?new TextEncoder().encode(s):s));
const HASH=/^[0-9a-f]{64}$/,ID=/^shr_[0-9a-f]{32}$/,UP=/^shf_[0-9a-f]{32}$/,ASK=/^ask_[0-9a-f]{32}$/;
// 依頼で選べるもの (§19)。PC でも同じ一覧で確かめる
const SHAPES=['wide','tall','square'],QUALITIES=['standard','high'],REASONS=['changed','missing','incomplete','interrupted','full','failed'];
// R2 に絵が残っているかもしれないのに、もう見せない依頼
const WASTE=`dirty>0 AND (hidden=1 OR state NOT IN ('taken','done'))`;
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
    // 棚。前からある表は変えず、足すだけにする。中身は R2 に、1 回の送信 (up) ごとに別の名前で置く。
    // dirty は R2 に物が残っているかもしれない印で、消し終わったら 0 にする
    this.sql.exec(`CREATE TABLE IF NOT EXISTS shelf(item TEXT PRIMARY KEY,up TEXT NOT NULL UNIQUE,grp TEXT NOT NULL)`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS ups(id TEXT PRIMARY KEY,item TEXT NOT NULL,digest TEXT NOT NULL,size INTEGER NOT NULL,cover INTEGER NOT NULL,seq INTEGER NOT NULL,about TEXT NOT NULL,created INTEGER NOT NULL,state TEXT NOT NULL,dirty INTEGER NOT NULL)`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS parts(up TEXT NOT NULL,n TEXT NOT NULL,PRIMARY KEY(up,n))`);
    // モデルごとに、棚に置いたことのある一番新しい決定の番号。外した後も残し、遅れて届いた古い決定を断る。名前などは持たない
    this.sql.exec(`CREATE TABLE IF NOT EXISTS seen(item TEXT PRIMARY KEY,seq INTEGER NOT NULL)`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS review_item(review TEXT PRIMARY KEY,item TEXT NOT NULL)`);
    // 依頼 (§19)。pc は受け取った PC の見分け、hidden は人が消したか期限が来た印。絵は R2 の <id>/<番号>
    this.sql.exec(`CREATE TABLE IF NOT EXISTS asks(id TEXT PRIMARY KEY,up TEXT NOT NULL,item TEXT NOT NULL,about TEXT NOT NULL,place INTEGER NOT NULL,shape TEXT NOT NULL,quality TEXT NOT NULL,device TEXT NOT NULL,retry TEXT NOT NULL,state TEXT NOT NULL,pc TEXT NOT NULL,reason TEXT NOT NULL,digest TEXT NOT NULL,size INTEGER NOT NULL,created INTEGER NOT NULL,changed INTEGER NOT NULL,hidden INTEGER NOT NULL,dirty INTEGER NOT NULL)`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS pcs(id TEXT PRIMARY KEY,seen INTEGER NOT NULL,accept INTEGER NOT NULL)`);
    this.inbox=new WindowInbox(this,{json,no,sha,HEAD,LIMITS,DAY});
  }
  all(q,...a){return this.sql.exec(q,...a).toArray()}
  one(q,...a){return this.all(q,...a)[0]}

  // 期限が来たものを消し、次に消す時刻を予約する。clean なら、見えなくした棚の中身も R2 から消す
  async sweep(clean){
    const t=this.now();
    this.ctx.storage.transactionSync(()=>{
      this.sql.exec(`DELETE FROM chunks WHERE review IN (SELECT id FROM reviews WHERE expires<=?)`,t);
      // 取り消した印は残す。消すと、同じ依頼の送り直しで復活してしまう
      this.sql.exec(`DELETE FROM reviews WHERE expires<=? AND state!='revoked'`,t);
      this.sql.exec(`DELETE FROM review_item WHERE review NOT IN (SELECT id FROM reviews WHERE state!='revoked')`);
      for(const u of this.all(`SELECT id FROM ups WHERE state='open' AND created<=?`,t-LIMITS.openMs))this.drop(u.id);
      this.sql.exec(`DELETE FROM code WHERE expires<=?`,t);
      this.sql.exec(`DELETE FROM replies WHERE at<=?`,t-LIMITS.replyDays*DAY);
      this.sql.exec(`DELETE FROM devices WHERE seen<=?`,t-LIMITS.deviceDays*DAY);
      this.inbox.expire(t);
      for(const a of this.all(`SELECT id FROM asks WHERE hidden=0 AND created<=?`,t-LIMITS.askDays*DAY))this.hide(a.id);
      this.sql.exec(`DELETE FROM asks WHERE hidden=1 AND dirty=0 AND created<=?`,t-LIMITS.askDays*DAY);
    });
    if(clean&&this.env.SHELF)for(const a of this.all(`SELECT * FROM asks WHERE ${WASTE}`)){
      try{
        await this.env.SHELF.delete(this.names(a).map(n=>`${a.id}/${n}`));
        this.sql.exec(`UPDATE asks SET dirty=0 WHERE id=? AND dirty=?`,a.id,a.dirty);
      }catch{}
    }
    if(clean&&this.env.SHELF)for(const u of this.all(`SELECT * FROM ups WHERE state='gone' AND dirty>0`)){
      try{
        await this.env.SHELF.delete([...this.names(u),'cover'].map(n=>`${u.id}/${n}`));
        // 消している間に遅れて届いた部分があれば、dirty が増えているので、もう一度消す
        this.sql.exec(`UPDATE ups SET dirty=0 WHERE id=? AND dirty=?`,u.id,u.dirty);
      }catch{}
    }
    const next=[this.one(`SELECT MIN(expires) t FROM reviews WHERE state!='revoked'`).t,this.one(`SELECT MIN(expires) t FROM code`).t].filter(x=>x!=null);
    const oldest=this.one(`SELECT MIN(at) t FROM replies`).t;if(oldest!=null)next.push(oldest+LIMITS.replyDays*DAY);
    const open=this.one(`SELECT MIN(created) t FROM ups WHERE state='open'`).t;if(open!=null)next.push(open+LIMITS.openMs);
    const ask=this.one(`SELECT MIN(created) t FROM asks WHERE hidden=0`).t;if(ask!=null)next.push(ask+LIMITS.askDays*DAY);
    const inbox=this.inbox.next();if(inbox!=null)next.push(inbox);
    const alarm=await this.ctx.storage.getAlarm();
    // 消せなかったものは 10 分ごとにやり直す。要求が続いても、予約を先へ延ばし続けない
    if(this.one(`SELECT COUNT(*) n FROM ups WHERE state='gone' AND dirty>0`).n+this.one(`SELECT COUNT(*) n FROM asks WHERE ${WASTE}`).n)next.push(alarm!=null&&alarm>t&&alarm<=t+LIMITS.retryMs?alarm:t+LIMITS.retryMs);
    const at=next.length?Math.min(...next):null;
    if(at!==alarm)at===null?await this.ctx.storage.deleteAlarm():await this.ctx.storage.setAlarm(at);
  }
  async alarm(){await this.sweep(true)}
  names(u){return Array.from({length:Math.ceil(u.size/LIMITS.chunk)},(_,n)=>String(n))}
  // 先に見えなくする。中身は sweep が消す。ID は残し、同じ依頼では復活させない
  drop(id){
    this.sql.exec(`DELETE FROM shelf WHERE up=?`,id);
    this.sql.exec(`DELETE FROM parts WHERE up=?`,id);
    this.sql.exec(`UPDATE ups SET state='gone',about='' WHERE id=?`,id);
  }
  // 人が外す。そのモデルの送りかけもやめる。残すと、外した後に届いて棚に戻ってしまう
  remove(id){
    const u=this.one(`SELECT item,state FROM ups WHERE id=?`,id);if(!u)return json({ok:true});
    const now=this.one(`SELECT up FROM shelf WHERE item=?`,u.item)?.up;
    // 見ていた版がもう替わっていたら、外れていないのに「外した」と答えない
    if(now&&now!==id&&u.state!=='open')return no(410,'gone','新しいものに替わっています。一覧を読み直してから外してください');
    this.ctx.storage.transactionSync(()=>{
      if(now===id)for(const o of this.all(`SELECT id FROM ups WHERE item=? AND state='open'`,u.item))this.drop(o.id);
      // その世界をスマホから外したのだから、頼んだ絵も残さない (§19)
      if(now===id)for(const a of this.all(`SELECT id FROM asks WHERE item=? AND hidden=0`,u.item))this.hide(a.id);
      this.drop(id)});
    return json({ok:true});
  }

  async fetch(request){
    try{
      await this.sweep();
      const res=await this.route(request,new URL(request.url));
      if(request.method!=='GET')await this.sweep(true);
      return res;
    }catch{return no(500,'internal','処理に失敗しました')}
  }

  async route(q,url){
    const path=url.pathname,m=q.method;
    if(path.startsWith('/api/pc/'))return await this.isPc(q)?this.pc(q,m,path.slice(8).split('/')):no(401,'unauthorized','PC の鍵が違います');
    // iOS はホーム画面へ追加するとき、Cookie を付けずに取りに来ることがある。中身は公開してよい絵だけ
    if(m==='GET'&&path==='/icon.png')return new Response(icon,{headers:{...HEAD,'cache-control':'public, max-age=86400','content-type':'image/png'}});
    // 圏外用の部品。作品のことは何も入っていない
    if(m==='GET'&&path==='/sw.js')return new Response(sw,{headers:{...HEAD,'content-type':'text/javascript; charset=utf-8'}});
    // 値を変える要求は、同じ生成元のページからだけ
    if(m!=='GET'&&q.headers.get('origin')!==url.origin)return no(403,'forbidden','別の場所からの要求は受けません');
    if(m==='POST'&&path==='/api/pair')return this.pair(q);
    const device=await this.device(q);
    // 未登録の相手には、その版があるかどうかも教えない
    if(!device)return m==='GET'&&(path==='/'||path.startsWith('/r/')||/^\/s\/[^/]*$/.test(path))?html(page('pair'),401):no(401,'unauthorized','この端末は登録されていません');
    if(m==='GET'&&path==='/')return html(page('app',this.reviews()));
    if(path==='/api/windows'||path.startsWith('/api/windows/'))return this.inbox.phone(q,url,device);
    if(m==='GET'&&path==='/api/shelf')return json({shelf:!!this.env.SHELF,items:this.items(),reviews:this.reviews(),asks:this.asks(device.id),pc:this.pcState()});
    const [,r,id,tail,...rest]=path.split('/');
    if(path==='/api/device'){
      if(m==='GET')return json({name:device.name,created:device.created,until:device.seen+LIMITS.deviceDays*DAY});
      // 自分の登録だけを外せる
      if(m==='DELETE'){this.unpair(device.id);return json({ok:true},200,{'set-cookie':'__Host-kai=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0'})}
    }
    if(r==='s'&&UP.test(id)&&!rest.length)return this.shelf(q,m,id,tail);
    if(r==='api'&&id==='shelf'&&UP.test(tail)&&rest.length<2)return this.arrange(q,m,tail,rest[0]);
    if(r==='api'&&id==='asks'&&ASK.test(tail)&&rest.length<2)return this.ask(q,m,tail,rest[0],device);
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
    if(d&&this.now()-d.seen>3600_000){d.seen=this.now();this.sql.exec(`UPDATE devices SET seen=? WHERE id=?`,d.seen,d.id)}
    return d;
  }

  serve(row){
    let n=0;const next=()=>this.one(`SELECT body FROM chunks WHERE review=? AND n=?`,row.id,n++)?.body;
    // 1 MB ずつ読み、全体をメモリーに載せない
    const body=new ReadableStream({pull(c){const b=next();b?c.enqueue(new Uint8Array(b)):c.close()}});
    return html(body);
  }

  reviews(){return this.all(`SELECT r.id,r.title,r.expires,i.item FROM reviews r LEFT JOIN review_item i ON i.review=r.id WHERE r.state='ready' ORDER BY r.created DESC`)}
  items(){return this.all(`SELECT u.id,u.item,u.about,u.size,u.cover,u.seq,u.created,s.grp FROM shelf s JOIN ups u ON u.id=s.up ORDER BY u.created DESC`)
    .map(({about,grp,cover,...u})=>({...u,cover:cover>0,group:grp,about:JSON.parse(about)}))}

  // ---- 棚 (iPhone) ----
  async shelf(q,m,id,tail){
    const u=this.one(`SELECT u.* FROM shelf s JOIN ups u ON u.id=s.up WHERE s.up=?`,id);
    if(m==='POST'&&tail==='reply')return u?this.reply(q,id):no(410,'gone','棚から外されたか、新しいものに替わりました');
    if(m!=='GET'||(tail!==undefined&&tail!=='cover'))return no(404,'not_found','ありません');
    const get=n=>this.env.SHELF.get(`${id}/${n}`);
    if(tail==='cover'){
      const o=u?.cover&&this.env.SHELF?await get('cover'):null;
      if(!o)return no(404,'not_found','ありません');
      const b=await o.arrayBuffer();
      return new Response(b,{headers:{...HEAD,'content-type':new Uint8Array(b)[0]===0xff?'image/jpeg':'image/png'}})}
    if(!u)return html(page('gone'),404);
    // 最初の部分は先に読み、無ければ途中で切れた画面ではなく理由を返す
    let next=this.env.SHELF?await get(0):null,n=0;const all=this.names(u).length;
    if(!next)return no(503,'unavailable','棚の中身を読めませんでした。PC の界からもう一度送ってください');
    return html(new ReadableStream({async pull(c){
      if(!next){c.error(Error('missing part'));return}
      c.enqueue(new Uint8Array(await next.arrayBuffer()));
      if(++n<all)next=await get(n);else c.close()}}));
  }
  async arrange(q,m,id,tail){
    const has=()=>this.one(`SELECT item FROM shelf WHERE up=?`,id),gone=no(410,'gone','棚から外されたか、新しいものに替わりました。読み直してください');
    if(m==='DELETE'&&tail===undefined)return this.remove(id);
    if(m!=='PUT'||tail!=='group')return no(404,'not_found','ありません');
    const v=await this.read(q),g=typeof v?.group==='string'?v.group.trim():null;
    if(g===null||[...g].length>LIMITS.group)return no(400,'invalid_argument',`まとまりの名前は ${LIMITS.group} 文字までです`);
    if(!has())return gone;
    this.sql.exec(`UPDATE shelf SET grp=? WHERE up=?`,g,id);
    return json({ok:true});
  }

  // ---- 依頼 (iPhone) ----
  // 1 台でも受け取るなら頼める。受け取らない設定の PC は、ほかの PC の分を止めない。まだ誰も来ていなければ、閉じているのと同じ
  pcState(){const all=this.all(`SELECT * FROM pcs`),on=all.filter(p=>p.accept);return on.some(p=>this.now()-p.seen<=LIMITS.awayMs)?'open':all.length&&!on.length?'refusing':'closed'}
  asks(device){return this.all(`SELECT * FROM asks WHERE hidden=0 ORDER BY created DESC,rowid DESC`).map(a=>({id:a.id,up:a.up,item:a.item,about:JSON.parse(a.about),place:a.place,shape:a.shape,quality:a.quality,
    state:a.state,reason:a.reason,retry:a.retry,created:a.created,changed:a.changed,mine:a.device===device,...(a.state==='done'?{size:a.size,sha256:a.digest}:{})}))}
  // 終わっていない依頼だけが変わる。状態は戻らない
  turn(id,state,reason=''){this.sql.exec(`UPDATE asks SET state=?,reason=?,changed=? WHERE id=? AND state IN ('waiting','taken')`,state,reason,this.now(),id)}
  hide(id){this.turn(id,'cancelled');this.sql.exec(`DELETE FROM parts WHERE up=?`,id);this.sql.exec(`UPDATE asks SET hidden=1,about='{}' WHERE id=?`,id)}
  // 登録を外した端末の、終わっていない依頼を描かない
  unpair(id){this.ctx.storage.transactionSync(()=>{for(const a of this.all(`SELECT id FROM asks WHERE device=?`,id))this.turn(a.id,'cancelled');this.sql.exec(`DELETE FROM devices WHERE id=?`,id);this.inbox.expire(this.now())})}
  async ask(q,m,id,tail,device){
    const row=()=>this.one(`SELECT * FROM asks WHERE id=? AND hidden=0`,id),gone=()=>no(410,'gone','この依頼はもうありません。読み直してください');
    if(m==='PUT'&&tail===undefined)return this.askNew(await this.read(q),id,device);
    const a=row();
    if(m==='GET'&&tail==='picture')return a?.state==='done'?this.picture(a):no(404,'not_found','ありません');
    if(m==='POST'&&tail==='cancel'){
      if(!a)return gone();
      this.turn(id,'cancelled');const now=row().state;
      return now==='cancelled'?json({state:now}):no(409,'conflict','もう終わっています。読み直してください')}
    if(m==='DELETE'&&tail===undefined){
      if(!a)return json({ok:true});
      if(a.state==='waiting'||a.state==='taken')return no(409,'conflict','先に取り消してください');
      this.hide(id);return json({ok:true})}
    return no(404,'not_found','ありません');
  }
  askNew(v,id,device){
    const keys=['up','place','shape','quality','retry'],bad=no(400,'invalid_argument','頼めるのは、場所・縦横・画質の選択だけです');
    if(!v||Array.isArray(v)||Object.keys(v).some(k=>!keys.includes(k))||!UP.test(v.up)||!whole(v.place,0,LIMITS.places-1)||!SHAPES.includes(v.shape)||!QUALITIES.includes(v.quality)||!(v.retry===undefined||ASK.test(v.retry)))return bad;
    const retry=v.retry??'',old=this.one(`SELECT * FROM asks WHERE id=?`,id);
    if(old)return old.hidden?no(410,'gone','消した依頼です。もう一度頼んでください')
      :old.up===v.up&&old.place===v.place&&old.shape===v.shape&&old.quality===v.quality&&old.retry===retry?json({state:old.state}):no(409,'conflict','同じ ID で違う内容が送られています');
    if(!this.env.SHELF)return no(503,'unavailable','絵の置き場所 (R2) がまだ用意されていません');
    // 登録を外された後に、読みかけの要求が残らないようにする
    if(!this.one(`SELECT 1 x FROM devices WHERE id=?`,device.id))return no(401,'unauthorized','この端末は登録されていません');
    const u=this.one(`SELECT u.* FROM shelf s JOIN ups u ON u.id=s.up WHERE s.up=?`,v.up),about=u&&JSON.parse(u.about);
    if(!u||about.kind!=='world')return no(410,'gone','この世界は、棚から外されたか、新しいものに替わりました。読み直してください');
    if(!about.stills)return no(409,'unsupported','この世界は、前の版の界で出したものです。PC の界でもう一度「スマホの窓に出す」と、頼めます');
    if(v.place>=about.places.length)return bad;
    if(retry){const o=this.one(`SELECT state FROM asks WHERE id=? AND hidden=0`,retry);if(!o||!['failed','cancelled'].includes(o.state))return no(409,'conflict','やり直せるのは、失敗したか取り消した依頼だけです')}
    if(this.pcState()==='refusing')return no(409,'not_accepting','PC が受け取らない設定です。PC の界の「スマホへ送る」で変えられます');
    if(this.one(`SELECT COUNT(*) n FROM asks WHERE state='waiting'`).n>=LIMITS.asks)return no(409,'limit_exceeded',`待っている依頼は ${LIMITS.asks} 件までです。終わるのを待つか、取り消してください`);
    if(this.one(`SELECT COUNT(*) n FROM asks`).n>=LIMITS.askRows)return no(409,'limit_exceeded',`依頼は ${LIMITS.askDays} 日で ${LIMITS.askRows} 件までです`);
    const t=this.now();
    this.sql.exec(`INSERT INTO asks VALUES(?,?,?,?,?,?,?,?,?,'waiting','','','',0,?,?,0,0)`,id,v.up,u.item,JSON.stringify({project:about.project,model:about.model,place:about.places[v.place]}),v.place,v.shape,v.quality,device.id,retry,t,t);
    return json({state:'waiting'});
  }
  async picture(a){
    let n=0,next=this.env.SHELF?await this.env.SHELF.get(`${a.id}/0`):null;const all=this.names(a).length;
    if(!next)return no(503,'unavailable','絵を読めませんでした。PC の作品のフォルダには残っています');
    return new Response(new ReadableStream({pull:async c=>{
      if(!next){c.error(Error('missing part'));return}
      c.enqueue(new Uint8Array(await next.arrayBuffer()));
      if(++n<all)next=await this.env.SHELF.get(`${a.id}/${n}`);else c.close()}}),{headers:{...HEAD,'content-type':'image/png'}});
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
    if(what==='windows')return this.inbox.pc(q,new URL(q.url),id,n);
    if(what==='asks')return this.askPc(q,m,id,n);
    if(what==='shelf')return UP.test(id)?this.store(q,m,id,n):no(400,'invalid_argument','ID の形が正しくありません');
    const key=[m,what,id===undefined?'':'id',n===undefined?'':/^\d+$/.test(n)?'n':n].filter(Boolean).join(' ');
    if(what==='reviews'&&id!==undefined&&!ID.test(id))return no(400,'invalid_argument','ID の形が正しくありません');
    switch(key){
      case 'GET state':return json({shelf:this.items(),shelf_ready:!!this.env.SHELF,window:true,asks_ready:true,asks:this.asks(''),reviews:this.all(`SELECT id,title,size,created,expires,state FROM reviews WHERE state!='revoked' ORDER BY created DESC`),devices:this.all(`SELECT id,name,created,seen FROM devices ORDER BY created`),replies:this.one(`SELECT COUNT(*) n FROM replies`).n});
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
      case 'DELETE devices id':this.unpair(id);return json({ok:true});
    }
    return no(404,'not_found','ありません');
  }
  open(v,id){
    if(!v||!HASH.test(v.digest)||!(v.item==null||HASH.test(v.item))||!text(v.title,200)||!whole(v.size,1,LIMITS.html)||!whole(v.days,1,LIMITS.days))return no(400,'invalid_argument','送る内容の説明が正しくありません');
    const old=this.one(`SELECT * FROM reviews WHERE id=?`,id);
    if(old){
      if(old.state==='revoked')return no(410,'gone','取り消したレビューです。送り直すときは、新しい依頼にしてください');
      return old.digest===v.digest&&old.size===v.size?json({state:old.state,expires:old.expires}):no(409,'conflict','同じ ID で違う内容が送られています')}
    if(this.one(`SELECT COALESCE(SUM(size),0) n FROM reviews WHERE state!='revoked'`).n+v.size>LIMITS.total)return no(409,'limit_exceeded','預けている量が上限の 200 MB を超えます。使わないレビューを取り消してください');
    const t=this.now(),expires=t+v.days*DAY;
    this.sql.exec(`INSERT INTO reviews VALUES(?,?,?,?,?,?,'open')`,id,v.digest,v.title,v.size,t,expires);
    if(v.item)this.sql.exec(`INSERT OR REPLACE INTO review_item VALUES(?,?)`,id,v.item);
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

  // ---- 依頼 (PC) ----
  // R2 に置いてある量。消し終わっていないものも数える
  kept(){return this.one(`SELECT COALESCE(SUM(size+cover),0) n FROM ups WHERE dirty>0`).n+this.one(`SELECT COALESCE(SUM(size),0) n FROM asks WHERE dirty>0`).n}
  async askPc(q,m,id,n){
    if(m==='PUT'&&ASK.test(id)&&/^\d{1,3}$/.test(n??''))return this.askPart(q,id,Number(n));
    const v=await this.read(q),by=v?.by;
    if(!HASH.test(by??''))return no(400,'invalid_argument','PC の見分けの形が正しくありません');
    if(m==='POST'&&id==='poll'&&n===undefined){
      if(typeof v.accept!=='boolean')return no(400,'invalid_argument','受け取るかどうかがありません');
      this.sql.exec(`INSERT OR REPLACE INTO pcs VALUES(?,?,?)`,by,this.now(),v.accept?1:0);
      // 使わなくなった PC や保存先が、いつまでも「受け取る」と答えないようにする
      this.sql.exec(`DELETE FROM pcs WHERE seen<=?`,this.now()-LIMITS.pcDays*DAY);
      const pick=`SELECT id,up,place,shape,quality FROM asks WHERE `;
      return json({taken:this.all(pick+`state='taken' AND pc=? ORDER BY created`,by),
        // 描いている間に取り消されたもの。PC が片付けたと答えるまで伝える
        stopped:this.all(pick+`state='cancelled' AND pc=? ORDER BY created`,by),
        // どの窓を出したかは PC だけが知っているので、待っているものを全部見せて、PC に選ばせる
        waiting:v.accept?this.all(pick+`state='waiting' ORDER BY created,rowid`):[]})}
    if(!ASK.test(id))return no(404,'not_found','ありません');
    const a=this.one(`SELECT * FROM asks WHERE id=?`,id),mine=a?.pc===by,gone=()=>no(410,'gone','この依頼は、取り消されたか、ほかの PC が受け取りました');
    if(m==='POST'&&n==='take'){
      // 応答が届かずに聞き直した同じ PC には、もう一度「受け取れた」と答える
      if(a?.state==='waiting')this.sql.exec(`UPDATE asks SET state='taken',pc=?,changed=? WHERE id=?`,by,this.now(),id);
      else if(!(mine&&a.state==='taken'))return gone();
      return json({state:'taken'})}
    if(!mine)return gone();
    if(m==='POST'&&n==='end'){
      if(v.state==='failed'?!REASONS.includes(v.reason):v.state!=='cancelled')return no(400,'invalid_argument','終わり方の形が正しくありません');
      this.turn(id,v.state,v.state==='failed'?v.reason:'');
      // PC が片付けたので、もう伝えない
      this.sql.exec(`UPDATE asks SET pc='' WHERE id=? AND state='cancelled'`,id);
      return json({state:this.one(`SELECT state FROM asks WHERE id=?`,id).state})}
    if(m==='PUT'&&n===undefined){
      if(!HASH.test(v.digest??'')||!whole(v.size,1,LIMITS.html))return no(400,'invalid_argument','絵の説明が正しくありません');
      if(a.state==='done')return a.digest===v.digest?json({state:'done'}):no(409,'conflict','違う絵を、もう受け取っています');
      if(a.state!=='taken')return gone();
      if(!this.env.SHELF)return no(503,'unavailable','絵の置き場所 (R2) がまだ用意されていません');
      if(a.digest&&(a.digest!==v.digest||a.size!==v.size))return no(409,'conflict','同じ依頼に、違う絵が送られています');
      if(!a.digest){
        if(this.kept()+v.size>LIMITS.shelfTotal)return no(409,'limit_exceeded','棚と絵の合計が上限の 2 GB を超えます');
        this.sql.exec(`UPDATE asks SET digest=?,size=?,dirty=1 WHERE id=?`,v.digest,v.size,id)}
      return json({state:'taken'})}
    if(m==='POST'&&n==='done'){
      if(a.state==='done')return json({state:'done'});
      if(a.state!=='taken')return gone();
      if(!a.digest||this.one(`SELECT COUNT(*) n FROM parts WHERE up=?`,id).n!==this.names(a).length)return no(409,'conflict','まだ全部届いていません');
      this.turn(id,'done');return json({state:'done'})}
    return no(404,'not_found','ありません');
  }
  // 送る絵を先に決めた PC だけが、ここまで来る
  async askPart(q,id,n){
    const row=()=>this.one(`SELECT * FROM asks WHERE id=? AND state='taken' AND digest!=''`,id),a=row();
    const want=a?Math.min(LIMITS.chunk,a.size-n*LIMITS.chunk):0;
    // 断るときも本文は読み切る。読まずに閉じると、断った理由が PC に届かないことがある
    const b=await this.body(q,LIMITS.chunk);
    if(want<=0)return no(409,'conflict','受け付けていない部分です');
    if(b?.length!==want)return no(400,'invalid_argument','部分の大きさが違います');
    // 置いている間に取り消されたら、消し忘れないよう、もう一度印を付ける
    try{await this.env.SHELF.put(`${id}/${n}`,b)}finally{if(!row())this.sql.exec(`UPDATE asks SET dirty=dirty+1 WHERE id=?`,id)}
    if(!row())return no(409,'conflict','受け付けていない部分です');
    this.sql.exec(`INSERT OR REPLACE INTO parts VALUES(?,?)`,id,String(n));
    return json({ok:true});
  }

  // ---- 棚 (PC) ----
  async store(q,m,id,n){
    if(m==='DELETE'&&n===undefined)return this.remove(id);
    if(!this.env.SHELF)return no(503,'unavailable','棚の置き場所 (R2) がまだ用意されていません。レビューはそのまま使えます');
    if(m==='PUT'&&n===undefined)return this.shelfOpen(await this.read(q,16*1024),id);
    if(m==='PUT'&&(n==='cover'||/^\d{1,4}$/.test(n)))return this.shelfPart(q,id,n==='cover'?n:String(Number(n)));
    if(m==='POST'&&n==='ready')return this.shelfReady(id);
    return no(404,'not_found','ありません');
  }
  // 前に置いたものより古い決定では、棚を戻さない。外した後も同じ
  stale(item,seq){const c=this.one(`SELECT seq FROM seen WHERE item=?`,item);return c&&c.seq>seq?no(409,'conflict','これより新しいものを、前に棚へ置いています。いまのものを送ってください'):null}
  model(a){return whole(a.number,1,1e9)&&typeof a.note==='string'&&a.note.length<=1000&&Array.isArray(a.size)&&a.size.length===3&&a.size.every(Number.isFinite)&&whole(a.triangles,0,1e9)&&text(a.status,20)}
  world(a){return (a.stills===undefined||a.stills===true)&&Array.isArray(a.places)&&whole(a.places.length,1,LIMITS.places)&&a.places.every(p=>text(p,200))}
  shelfOpen(v,id){
    const a=v?.about;
    if(!v||!HASH.test(v.digest)||!HASH.test(v.item)||!whole(v.size,1,LIMITS.html)||!whole(v.cover,0,LIMITS.cover)||!whole(v.seq,1,1e9)
      ||!a||!text(a.project,200)||!text(a.model,200)||!(a.kind==='world'?this.world(a):a.kind===undefined&&this.model(a)))return no(400,'invalid_argument','送る内容の説明が正しくありません');
    const old=this.one(`SELECT * FROM ups WHERE id=?`,id);
    if(old){
      if(old.state==='gone')return no(410,'gone','棚から外したか、期限までに届かなかった送信です。送り直すときは、新しい依頼にしてください');
      return old.digest===v.digest&&old.size===v.size&&old.cover===v.cover&&old.item===v.item?json({state:old.state}):no(409,'conflict','同じ ID で違う内容が送られています')}
    const late=this.stale(v.item,v.seq);if(late)return late;
    if(!this.one(`SELECT 1 x FROM shelf WHERE item=?`,v.item)&&this.one(`SELECT COUNT(*) n FROM shelf`).n>=LIMITS.shelf)return no(409,'limit_exceeded','棚に置けるのは 200 個までです。使わないものを外してください');
    // 消し終わっていないものも、置いてある量に数える
    if(this.kept()+v.size+v.cover>LIMITS.shelfTotal)return no(409,'limit_exceeded','棚の合計が上限の 2 GB を超えます。使わないものを外してください');
    const about={project:a.project,model:a.model,...(a.kind==='world'?{kind:'world',places:a.places,...(a.stills?{stills:true}:{})}:{number:a.number,note:a.note,size:a.size,triangles:a.triangles,status:a.status})};
    this.sql.exec(`INSERT INTO ups VALUES(?,?,?,?,?,?,?,?,'open',1)`,id,v.item,v.digest,v.size,v.cover,v.seq,JSON.stringify(about),this.now());
    return json({state:'open'});
  }
  async shelfPart(q,id,n){
    const row=()=>this.one(`SELECT * FROM ups WHERE id=? AND state='open'`,id),u=row();
    const want=!u?0:n==='cover'?u.cover:Math.min(LIMITS.chunk,u.size-Number(n)*LIMITS.chunk);
    if(want<=0)return no(409,'conflict','受け付けていない部分です');
    const b=await this.body(q,LIMITS.chunk);
    if(b?.length!==want)return no(400,'invalid_argument','部分の大きさが違います');
    // 置いている間に外されたら、消し忘れないよう、もう一度印を付ける
    try{await this.env.SHELF.put(`${id}/${n}`,b)}finally{if(!row())this.sql.exec(`UPDATE ups SET dirty=dirty+1 WHERE id=?`,id)}
    if(!row())return no(409,'conflict','受け付けていない部分です');
    this.sql.exec(`INSERT OR REPLACE INTO parts VALUES(?,?)`,id,n);
    return json({ok:true});
  }
  shelfReady(id){
    const u=this.one(`SELECT * FROM ups WHERE id=? AND state!='gone'`,id);
    if(!u)return no(410,'gone','棚から外したか、期限までに届かなかった送信です');
    if(u.state==='ready')return json({state:'ready'});
    if(this.one(`SELECT COUNT(*) n FROM parts WHERE up=?`,id).n!==this.names(u).length+(u.cover?1:0))return no(409,'conflict','まだ全部届いていません');
    const late=this.stale(u.item,u.seq);if(late)return late;
    const old=this.one(`SELECT up,grp FROM shelf WHERE item=?`,u.item);
    if(!old&&this.one(`SELECT COUNT(*) n FROM shelf`).n>=LIMITS.shelf)return no(409,'limit_exceeded','棚に置けるのは 200 個までです。使わないものを外してください');
    this.ctx.storage.transactionSync(()=>{
      if(old)this.drop(old.up);
      this.sql.exec(`UPDATE ups SET state='ready' WHERE id=?`,id);
      this.sql.exec(`INSERT INTO shelf VALUES(?,?,?)`,u.item,id,old?.grp??'');
      this.sql.exec(`INSERT OR REPLACE INTO seen VALUES(?,?)`,u.item,u.seq);
    });
    return json({state:'ready'});
  }
}
