// 手元の試験用に、本物の worker.mjs を Node の上で動かす。Cloudflare には触れない。
//   node cloud/local.mjs <PC の鍵の SHA-256> [ポート] [データベースのファイル]
// R2 の代わりはメモリーに置く。KAI_NO_R2=1 で R2 が無い状態、POST /__test/r2?fail=1 で削除の失敗を試せる
// 起動すると 1 行目にポート番号を出し、標準入力が閉じると終わる。時計は POST /__test/advance?ms= で進められる
import {createServer} from 'node:http';
import {DatabaseSync} from 'node:sqlite';
import worker,{Relay} from './worker.mjs';

const db=new DatabaseSync(process.argv[4]||':memory:');let alarm=null,skip=0,r2Fails=false;
const bind=v=>v instanceof ArrayBuffer?new Uint8Array(v):v;
const storage={
  sql:{exec(q,...a){const s=db.prepare(q);const rows=/^\s*SELECT/i.test(q)?s.all(...a.map(bind)):(s.run(...a.map(bind)),[]);return {toArray:()=>rows,[Symbol.iterator]:()=>rows[Symbol.iterator]()}}},
  transactionSync(f){db.exec('BEGIN');try{const v=f();db.exec('COMMIT');return v}catch(e){db.exec('ROLLBACK');throw e}},
  async getAlarm(){return alarm},async setAlarm(t){alarm=t},async deleteAlarm(){alarm=null}
};
const objects=new Map;
const bucket={
  async put(k,b){objects.set(k,b.slice())},
  async get(k){const b=objects.get(k);return b?{async arrayBuffer(){return b.slice().buffer}}:null},
  async delete(ks){if(r2Fails)throw Error('試験用の失敗');for(const k of [ks].flat())objects.delete(k)}
};
const env={PC_KEY_HASH:process.argv[2]||'',...(process.env.KAI_NO_R2?{}:{SHELF:bucket})};
const relay=new Relay({storage},env);relay.now=()=>Date.now()+skip;
// Rust の Wire は手元の http://kai.test で https://kai.test を模擬する。
relay.inbox.origin=url=>url.origin==='http://kai.test'?'https://kai.test':null;
env.RELAY={idFromName:n=>n,get:()=>relay};

const server=createServer(async(q,s)=>{
  const url=new URL(q.url,`http://${q.headers.host}`);
  if(url.pathname==='/__test/r2'){r2Fails=url.searchParams.get('fail')==='1';return s.end('{}')}
  if(url.pathname==='/__test/advance'){
    // 要求が来なくても、予約した時刻に消えることを確かめるため、alarm だけを動かす
    skip+=Number(url.searchParams.get('ms'));if(alarm!==null&&alarm<=relay.now()){alarm=null;await relay.alarm()}
    return s.end(JSON.stringify({chunks:db.prepare('SELECT COUNT(*) n FROM chunks').get().n,objects:objects.size}))}
  const body=['GET','HEAD'].includes(q.method)?undefined:ReadableStream.from(q);
  const request=new Request(url,{method:q.method,headers:q.headers,body,duplex:'half'});
  const r=await worker.fetch(request,env);
  // 取り消しなど、本文を使わずに答える操作もある。HTTP/1.0 で先に切ると、
  // 遅れて届く本文で Windows が接続をリセットし、応答が届かなくなる。
  if(request.body&&!request.bodyUsed&&!q.complete){
    try{for await(const _ of request.body){ /* 保存せずに読み捨てる */ }}
    catch(e){if(q.aborted)return;throw e}
  }
  s.writeHead(r.status,Object.fromEntries(r.headers));
  if(r.body)for await(const b of r.body)s.write(b);
  s.end();
});
server.listen(Number(process.argv[3]||0),'127.0.0.1',()=>console.log(server.address().port));
process.stdin.on('end',()=>process.exit()).resume();
