// 窓・棚・依頼・設定の画面 (ADR 0016・0017・0021)。作品の名前や説明は、必ず文字として入れる
import {inbox} from './inbox.mjs';
export const style=`:root{color-scheme:dark;--bg:#141b2b;--up:#202a40;--line:#36425c;--ink:#f1efec;--dim:#b3bbcb;--red:#d9322f;--snow:#e9e6e1;--l:max(env(safe-area-inset-left),16px);--r:max(env(safe-area-inset-right),16px);--nav:0px}
*{box-sizing:border-box;min-width:0;-webkit-tap-highlight-color:transparent}
body{margin:0;min-height:100dvh;background:var(--bg);color:var(--ink);font:16px/1.6 -apple-system,"Hiragino Sans","Yu Gothic UI",sans-serif;-webkit-text-size-adjust:100%}
h1,h2,nav button{font-family:"Hiragino Mincho ProN","Yu Mincho",serif}h1{font-size:30px;line-height:1.2;margin:0}h2{font-size:25px;line-height:1.3;margin:14px 0 2px;overflow-wrap:anywhere}h3{font-size:16px;margin:26px 0 8px;overflow-wrap:anywhere}p{margin:4px 0;overflow-wrap:anywhere}
button,input{font:inherit;color:inherit}button{min-height:44px;border:0;background:none;padding:0 14px;border-radius:22px;touch-action:manipulation}button:disabled{opacity:.55}button.go:disabled{background:var(--up);color:var(--dim);opacity:1}[hidden]{display:none!important}
:focus-visible{outline:2px solid var(--snow);outline-offset:2px}.dim{color:var(--dim);font-size:14px}.bad{color:#f0958b}
main{max-width:760px;margin:auto;padding:calc(env(safe-area-inset-top) + 16px) var(--r) calc(env(safe-area-inset-bottom) + 90px) var(--l)}
header{display:flex;align-items:center;justify-content:space-between;min-height:48px}header button{color:var(--dim);font-size:15px;margin-right:-14px;flex:none}
nav{position:fixed;z-index:1;inset:auto 0 0;display:grid;grid-template-columns:repeat(3,1fr);background:var(--bg);border-top:1px solid var(--line);padding:0 var(--r) env(safe-area-inset-bottom) var(--l)}
nav button{color:var(--dim);font-size:19px;min-height:56px;border-radius:0}nav button[aria-current=true]{color:var(--ink);box-shadow:inset 0 3px var(--red)}nav button.new::after{content:"";display:inline-block;width:9px;height:9px;border-radius:50%;background:var(--red);margin-left:7px;vertical-align:middle}
.row{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0 4px}.slide{flex-wrap:nowrap;overflow-x:auto;scrollbar-width:none;margin-left:calc(var(--l)*-1);margin-right:calc(var(--r)*-1);padding:3px var(--r) 3px var(--l)}.slide::-webkit-scrollbar{display:none}
.chip{flex:none;border:1px solid var(--line);background:var(--up)}.chip[aria-pressed=true]{background:var(--snow);color:#182036}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:20px 12px}.it{display:flex;flex-direction:column;align-items:stretch;justify-content:flex-start;padding:0;border-radius:8px;text-align:left;line-height:1.4}.wide{grid-column:1/-1}
.pic{position:relative;display:block;width:100%;aspect-ratio:4/3;border-radius:8px;background:#2a2e31;overflow:hidden}.wide .pic,#card .pic{aspect-ratio:16/10}.pic img{position:absolute;inset:0;width:100%;height:100%;object-fit:cover}
.pic b{position:absolute;left:8px;top:8px;font:700 13px/1 "Hiragino Mincho ProN","Yu Mincho",serif;background:var(--red);padding:6px 7px;border-radius:3px}.pic i{position:absolute;right:8px;bottom:8px;font:13px/1.6 -apple-system,sans-serif;background:#141b2be0;padding:0 8px;border-radius:4px}.pic i.new{background:var(--snow);color:#182036}
.it strong,.it small{display:block;overflow-wrap:anywhere}.it strong{margin-top:8px}.it small{font-size:13px;color:var(--dim)}
.li{display:flex;justify-content:space-between;align-items:center;gap:12px;border-top:1px solid var(--line);min-height:52px;width:100%;text-align:left;border-radius:0;padding:8px 0;color:inherit;text-decoration:none}.li span{overflow-wrap:anywhere}.li span:first-child{flex:none;max-width:60%}.li span:last-child{color:var(--dim);font-size:14px;text-align:right}.li span:last-child.bad{color:#f0958b}
.note{background:var(--up);border-radius:10px;padding:12px 14px;margin:12px 0}.note strong{display:block}.note .chip{display:block;margin-top:10px;background:var(--bg)}
.hall{display:block;width:100%;padding:0;margin:14px 0 22px;border-radius:14px;overflow:hidden;position:relative;text-align:left;aspect-ratio:4/5;max-height:68dvh;background:#2a2e31}.hall:only-of-type{aspect-ratio:auto;max-height:none;height:calc(100dvh - env(safe-area-inset-top) - env(safe-area-inset-bottom) - 160px)}.hall>img{position:absolute;inset:0;width:100%;height:100%;object-fit:cover}.hall>span{position:absolute;inset:auto 0 0;padding:70px 18px 18px;background:linear-gradient(#141b2b00,#141b2bee 70%);display:grid;gap:2px}.hall strong{font:700 28px/1.25 "Hiragino Mincho ProN","Yu Mincho",serif;overflow-wrap:anywhere}.hall em{font-style:normal;justify-self:start;background:var(--red);font-weight:700;min-height:46px;border-radius:23px;padding:0 26px;margin-top:10px;display:grid;place-items:center}.hall em.off{background:var(--up)}
#back{position:fixed;z-index:2;inset:0;background:#0b101cb8;display:flex;align-items:flex-end;justify-content:center}#card{background:var(--up);width:100%;max-width:760px;max-height:92dvh;overflow-y:auto;overscroll-behavior:contain;border-radius:18px 18px 0 0;padding:16px var(--r) 0 var(--l);outline:0}
.shut{position:sticky;bottom:0;margin:14px 0 0;background:var(--up);padding:8px 0 calc(env(safe-area-inset-bottom) + 12px)}.shut button{width:100%;background:var(--bg)}
dl{display:grid;grid-template-columns:repeat(3,1fr);gap:8px;margin:14px 0}dt{font-size:13px;color:var(--dim)}dd{margin:0;font-size:19px;font-variant-numeric:tabular-nums}
.go{display:grid;place-items:center;width:100%;min-height:50px;border-radius:25px;margin:14px 0;background:var(--red);color:#fff;font-weight:700;text-decoration:none}a.go:not([href]){background:var(--bg);color:var(--dim)}
.ask{border-top:1px solid var(--line);padding:14px 0}.ask p{margin:2px 0}.ask>.it{width:100%}.ask .pic.tall{aspect-ratio:4/5}.ask .row{margin:8px 0 0}#card .full{aspect-ratio:auto;height:min(62dvh,640px);background:var(--bg)}#card .full img{object-fit:contain}
input{width:100%;min-height:48px;padding:0 14px;border-radius:10px;border:1px solid var(--line);background:var(--bg)}input[type=search]{background:var(--up);margin-top:12px;-webkit-appearance:none}
.wait{background:linear-gradient(100deg,#202a40 40%,#2c3853 50%,#202a40 60%) 0 0/300% 100%;animation:wait 1.4s linear infinite}@keyframes wait{from{background-position:100% 0}to{background-position:0 0}}
@media (orientation:landscape) and (max-height:520px){:root{--nav:76px}nav{inset:0 auto 0 0;width:calc(var(--nav) + env(safe-area-inset-left));grid-template:repeat(3,1fr)/1fr;border:0;border-right:1px solid var(--line);padding:env(safe-area-inset-top) 0 env(safe-area-inset-bottom) env(safe-area-inset-left)}nav button[aria-current=true]{box-shadow:inset 3px 0 var(--red)}
main{max-width:none;margin:0;padding-left:calc(var(--nav) + env(safe-area-inset-left) + 16px);padding-bottom:calc(env(safe-area-inset-bottom) + 20px);--l:16px}.grid{grid-template-columns:repeat(auto-fill,minmax(180px,1fr))}.wide{grid-column:auto/span 2}.wide .pic{aspect-ratio:24/8.4}.hall,.hall:only-of-type{aspect-ratio:auto;height:calc(100dvh - 90px)}.hall>span{background:linear-gradient(90deg,#141b2be0,#141b2b00 75%);inset:0;align-content:end}#card:has(>.pic){display:grid;grid-template-columns:38% minmax(0,1fr);column-gap:18px;align-items:start}#card>*{grid-column:2}#card>.pic{grid-area:1/1/span 30;aspect-ratio:4/3}#card>h2{margin-top:0}#card>.shut{grid-column:1/-1}}
.code{font:14px/1.5 monospace;user-select:all;-webkit-user-select:all}
#card textarea{font:16px/1.5 monospace;color:inherit;background:var(--bg);border:1px solid var(--line);padding:10px;border-radius:8px;width:100%;height:28dvh;margin-top:12px}
@media (prefers-reduced-motion:reduce){.wait{animation:none}}`;

export const script=String.raw`"use strict";
const $=i=>document.getElementById(i),KEEP="kai-keep",SHELL="kai-shell",VERSION="2026-12-29 窓の受信箱";
const el=(t,text,cls,...kids)=>{const e=document.createElement(t);if(text!=null)e.textContent=text;if(cls)e.className=cls;e.append(...kids);return e};
const btn=(text,cls,f)=>{const b=el("button",text,cls);b.onclick=f;return b};
const li=(a,b,f)=>{const x=f?btn(null,"li",f):el("div",null,"li");x.append(el("span",a),el("span",b));return x};
const day=t=>new Date(t).toLocaleString("ja-JP",{dateStyle:"short",timeStyle:"short"}),date=t=>new Date(t).toLocaleDateString("ja-JP");
const mb=n=>n<1e5?(n?"0.1 MB 未満":"0 MB"):n>=1e9?(n/1e9).toFixed(1)+" GB":(n/1e6).toFixed(1)+" MB";
const STATUS={pass:"検証 合格",fail:"検証 不合格",unverified:"一部未検証"};
// D: 一覧。live: いま届いたものか。why: 届かなかった理由
let D=null,live=false,why="",read=0,kept={},tab="tana",kind="すべて",find="",now=null,me=null;
const can="serviceWorker" in navigator&&"caches" in self;
const world=x=>x.about.kind==="world",note=k=>{try{return localStorage.getItem(k)}catch{return null}};

// ---- 圏外用の写し ----
const cache=()=>caches.open(KEEP),mark=item=>"/kept/"+item;
async function readKept(){kept={};if(!can)return;const c=await cache();
  for(const q of await c.keys()){const m=/^\/kept\/([0-9a-f]{64})$/.exec(new URL(q.url).pathname);if(m)kept[m[1]]=await (await c.match(q)).json()}}
async function forget(item){const c=await cache(),k=kept[item];delete kept[item];await c.delete(mark(item));if(k)for(const p of ["","/cover"])await c.delete("/s/"+k.id+p)}
// 棚に無くなったものを端末からも消す。必ず、いま届いた一覧だけで判断する
async function prune(){for(const item of Object.keys(kept))if(!D.items.some(x=>x.item===item))await forget(item)}
async function keep(x){
  const c=await cache(),old=kept[x.item],put=async p=>{const r=await fetch(p);if(!r.ok)throw Error("読み込めませんでした");await c.put(p,r)};
  try{
    await put("/s/"+x.id);if(x.cover)await put("/s/"+x.id+"/cover");
    await c.put(mark(x.item),new Response(JSON.stringify(x)));kept[x.item]=x;
    if(old&&old.id!==x.id)for(const p of ["","/cover"])await c.delete("/s/"+old.id+p);
    await navigator.storage?.persist?.()}
  catch(e){if(old?.id!==x.id)for(const p of ["","/cover"])await c.delete("/s/"+x.id+p);
    throw Error(e.name==="QuotaExceededError"?"端末の空きが足りません。「設定」で、使わない写しを消せます":"保存できませんでした。電波のある所でもう一度押してください")}}
const wipe=()=>can?Promise.all([caches.delete(KEEP),caches.delete(SHELL)]):0;

// 初めて開いたときは、部品 (sw) が動く前に読まれている。すぐ圏外になっても棚が開くよう、骨組みと一覧を残しておく
async function first(r){const c=await caches.open(SHELL);if(!await c.match("/api/shelf"))await c.put("/api/shelf",r);
  if(!await c.match("/")){const h=await fetch("/");if(h.ok)await c.put("/",h)}}

// ---- 通信 ----
async function load(){
  try{
    let r;try{r=await fetch("/api/shelf")}catch{throw Error("電波が届いていないか、預かり先につながりません")}
    // 登録の画面に戻す。前に使えていたことは、この端末だけが覚えている
    if(r.status===401){await wipe();location.reload();return}
    if(!r.ok)throw Error("預かり先が応答しませんでした (状態 "+r.status+")");
    const copy=r.clone(),v=await r.json();D=v;live=!r.headers.has("x-kai-saved");read=Date.parse(r.headers.get("date"))||(live?Date.now():0);why=live?"":"電波が届いていないか、預かり先につながりません";
    if(live){try{localStorage.setItem("kai-was","1")}catch{}if(can)await first(copy).catch(()=>{})}
    await readKept();if(live)await prune()}
  catch(e){why=e.message;live=false;await readKept().catch(()=>{});D??={shelf:true,items:Object.values(kept),reviews:[],lost:true}}
  draw();if(now&&!$("card").querySelector("input"))detail(now);watch();jump()}
async function change(method,path,body){
  let r;try{r=await fetch(path,{method,headers:{"content-type":"application/json"},body:JSON.stringify(body??{})})}catch{throw Error("つながりませんでした。電波のある所でもう一度押してください")}
  if(r.status===401){await wipe();location.reload();throw Error("登録が切れました")}
  if(!r.ok)throw Error((await r.json().catch(()=>null))?.error?.message||"変えられませんでした")}

// ---- 部品 ----
const img=x=>{const i=el("img");i.alt="";i.decoding="async";i.onerror=()=>i.remove();i.src="/s/"+(live||!kept[x.item]?x.id:kept[x.item].id)+"/cover";return i};
const pic=x=>{const p=el("span",null,"pic"),k=kept[x.item];if(x.cover)p.append(img(x));if(!world(x))p.append(el("b","決"));if(k)p.append(k.id===x.id?el("i","保存済み"):el("i","新しい版あり","new"));return p};
const review=r=>{const a=li(r.title,day(r.expires)+" まで");const l=el("a",null,"li",...a.childNodes);l.href="/r/"+r.id;return l};
const label=x=>world(x)?"世界 ・ "+x.about.places.length+" か所":"決定版 r"+x.about.number;
const say=(title,text,...more)=>el("div",null,"note",el("strong",title),el("span",text,"dim"),...more);
const again=()=>btn("もう一度読む","chip",async e=>{const b=e.currentTarget;b.disabled=true;b.textContent="読んでいます…";await load()});
// 1 度目は聞き返し、2 度目で行う。失敗したら理由を出す
function twice(name,hint,ask,f){let sure=false;const x=li(name,hint,async()=>{const s=x.lastChild;s.className="bad";if(!sure){sure=true;s.textContent=ask;return}
  x.disabled=true;s.textContent="進めています…";try{await f()}catch(e){x.disabled=sure=false;s.textContent=e.message}});return x}
const head=t=>{const g=btn("設定",null,()=>go("settei"));return el("header",null,null,el("h1",t),...(tab==="settei"?[]:[g]))};
// 通信できていないときの知らせ。残してある物が使えるかも言う
function link(){
  if(live)return [];
  const have=Object.keys(kept).length;
  return [D.lost?say("一覧を読めませんでした",why+"。"+(have?"この端末に保存したものだけを出しています。":"電波の良い所で、もう一度読んでください。"),again())
    :say("圏外です",(read?day(read)+" に読んだ一覧です。":"最後に読んだ一覧です。")+(tab==="irai"?"今の進み具合は、つながると分かります。":have?"「保存済み」のものは開けます。":"保存したものが無いので、今は開けません。"),again())]}

// ---- 画面 ----
const go=t=>{if(t==="irai")fresh=seen;tab=t;draw();scrollTo(0,0)};
function draw(){
  for(const b of $("nav").children)b.setAttribute("aria-current",b.dataset.t===tab);
  badge();
  const m=$("main");
  if(!D){m.replaceChildren(head({mado:"窓",tana:"棚",irai:"依頼",settei:"設定"}[tab]),el("p","読み込んでいます…","dim"),el("div",null,"grid",...[1,2,3,4].map(()=>el("span",null,"pic wait"))));return}
  m.replaceChildren(...{mado,tana,irai,settei}[tab]())}
function mado(){
  const all=D.items.filter(world);
  return [head("窓"),...link(),...(all.length?all.map(x=>{
    const k=kept[x.item],open=live||k,b=btn(null,"hall",()=>open?location.href="/s/"+(live?x.id:k.id):detail(x.item));
    if(x.cover)b.append(img(x));
    b.append(el("span",null,null,el("strong",x.about.model),el("span",x.about.places.join("・"),"dim"),el("em",open?"中に入る":"圏外では入れません",open?"":"off")));return b})
    :[say("まだ世界がありません",live?"PC の界で世界を開き、「撮影」で場所にカメラを置いて「スマホの窓に出す」を押すと、ここから中に入れます。":"つながると、棚に出した世界がここに並びます。")])]}
function tana(){
  const list=el("div"),q=el("input"),kinds=["すべて","世界","モデル","レビュー","保存済み"];
  q.type="search";q.placeholder="名前・作品・まとまりで探す";q.setAttribute("aria-label","棚の中を探す");q.value=find;q.enterKeyHint="search";q.oninput=()=>{find=q.value;fill()};q.onkeydown=e=>{if(e.key==="Enter")q.blur()};
  const row=el("div",null,"row slide",...kinds.map(k=>{const b=btn(k,"chip",()=>{kind=k;for(const c of row.children)c.setAttribute("aria-pressed",c===b);fill()});b.setAttribute("aria-pressed",k===kind);return b}));
  const plain=s=>s.normalize("NFKC").toLowerCase();
  function fill(){
    const words=plain(find).split(/\s+/).filter(Boolean),hit=(...s)=>{const t=plain(s.join(" "));return words.every(w=>t.includes(w))};
    const items=D.items.filter(x=>(kind==="すべて"||kind===(world(x)?"世界":"モデル")||(kind==="保存済み"&&kept[x.item]))&&hit(x.about.model,x.about.project,x.group,x.about.note||"",...(x.about.places||[])));
    const reviews=(kind==="すべて"||kind==="レビュー"?D.reviews:[]).filter(r=>hit(r.title)),out=[];
    for(const g of [...new Set(items.map(x=>x.group))].sort((a,b)=>!a-!b||a.localeCompare(b,"ja")))
      out.push(el("h3",g||"まとまりなし"),el("div",null,"grid",...items.filter(x=>x.group===g).sort((a,b)=>world(b)-world(a)).map(x=>{const b=btn(null,world(x)?"it wide":"it",()=>detail(x.item));
        b.append(pic(x),el("strong",x.about.model),el("small",label(x)+" ・ "+x.about.project));return b})));
    if(reviews.length)out.push(el("h3","届いているレビュー"),...reviews.map(review));
    if(!out.length)out.push(words.length?say("見つかりません","「"+find.trim()+"」に合うものは、"+(kind==="すべて"?"棚":"「"+kind+"」の中")+"にありません。",btn("条件を消す","chip",()=>{find="";kind="すべて";draw()}))
      :kind==="保存済み"?say("保存したものはありません","棚のものを開いて「圏外でも見る」を押すと、電波の無い所でも見られます。")
      :kind==="レビュー"?say("届いているレビューはありません","PC の界から「スマホへ送る」と、期限までここに出ます。")
      :kind==="世界"?say("世界はまだありません","PC の界の「撮影」で「スマホの窓に出す」を押すと、ここに並びます。")
      :D.items.length||D.lost?say("ここには何もありません","ほかの種類を選んでください。"):say("棚は空です","PC の界で決定版を決めて「棚へ送る」と、ここに並びます。"));
    list.replaceChildren(...out)}
  fill();
  return [head("棚"),el("p","人が決めた決定版と、棚に出した世界。","dim"),...link(),...(D.shelf===false?[say("棚の置き場所がまだありません","PC の人が、預かり先に R2 を用意する必要があります。レビューは見られます。")]:[]),q,row,list]}

// ---- 依頼 ---- 選ぶだけで頼む。文章は送らない (CONTRACTS §19)
const SHAPES={tall:"縦長",wide:"横長",square:"正方形"},QUALITIES={standard:"標準",high:"高品質"};
const WHY={changed:"窓に出した後に、PC で世界が変わりました。PC の界で「スマホの窓に出す」をもう一度押すと、頼めます。",missing:"PC に、この窓を出した作品か、描いた絵が見つかりませんでした。",
  incomplete:"描けないものがあったので、止めました。くわしい理由は、PC の界の「処理」にあります。",interrupted:"描いている途中で、PC の界が閉じました。",
  full:"絵の置き場所がいっぱいか、使えません。棚の使わないものか、前の依頼を消してください。",failed:"PC で描けませんでした。くわしい理由は、PC の界の「処理」にあります。"};
const stamp=()=>Number(note("kai-asks"))||0,open_=a=>a.state==="waiting"||a.state==="taken",told=a=>a.state==="done"||a.state==="failed";
// seen: 見た中で一番新しい結果の時刻。fresh: 今回「依頼」を開く前の値
let seen=stamp(),fresh=seen,timer=0,pics=new Map;
const asks=()=>D?.asks||[],unseen=t=>asks().filter(a=>told(a)&&a.changed>t);
function badge(){const b=[...$("nav").children].find(b=>b.dataset.t==="irai"),n=tab==="irai"?0:unseen(seen).length;b.classList.toggle("new",n>0);n?b.setAttribute("aria-label","依頼、新しい結果 "+n+" 件"):b.removeAttribute("aria-label")}
// 終わっていない依頼があって、画面を見ている間だけ確かめる
function watch(){clearTimeout(timer);if(asks().some(open_))timer=setTimeout(peek,live&&D.pc==="open"?5000:15000)}
async function peek(){
  if(document.hidden)return watch();
  let r=null;try{r=await fetch("/api/shelf")}catch{}
  const ok=r?.ok&&!r.headers.has("x-kai-saved");
  // つながり方が変わったら、全部を読み直す
  if(ok!==live||r?.status===401)return load();
  if(ok){const v=await r.json(),same=JSON.stringify([v.asks,v.pc])===JSON.stringify([D.asks,D.pc]);D=v;
    if(!same)if(tab==="irai")draw();else badge()}
  watch()}
// 絵は、受け取った中身の SHA-256 を PC の値と照らしてから出す
function picture(a){
  if(!pics.has(a.id)){
    if(pics.size>=12){const [k,p]=pics.entries().next().value;pics.delete(k);p.then(x=>URL.revokeObjectURL(x.url)).catch(()=>{})}
    const p=(async()=>{const r=await fetch("/api/asks/"+a.id+"/picture").catch(()=>null);if(!r?.ok)throw Error("絵を読み込めませんでした");
      const b=await r.blob(),h=crypto.subtle&&[...new Uint8Array(await crypto.subtle.digest("SHA-256",await b.arrayBuffer()))].map(x=>x.toString(16).padStart(2,"0")).join("");
      if(h&&h!==a.sha256)throw Error("届いた絵が、PC の絵と違います");return {url:URL.createObjectURL(b),blob:b,same:!!h}})();
    pics.set(a.id,p);p.catch(()=>pics.delete(a.id))}
  return pics.get(a.id)}
const lazy="IntersectionObserver" in self?new IntersectionObserver(es=>{for(const e of es)if(e.isIntersecting){lazy.unobserve(e.target);e.target.fill()}},{rootMargin:"300px"}):null;
function frame(a,cls){
  const p=el("span",null,"pic wait "+(cls||""));
  p.fill=()=>picture(a).then(x=>{const i=el("img");i.alt=a.about.model+"、"+a.about.place;i.src=x.url;p.classList.remove("wait");p.prepend(i)}).catch(e=>{p.classList.remove("wait");p.append(el("i",e.message))});
  if(cls==="full"||!lazy)p.fill();else lazy.observe(p);return p}
const kinds=a=>SHAPES[a.shape]+" ・ "+QUALITIES[a.quality];
function one(a){
  const t=el("strong",a.about.place),sub=el("p",a.about.model+" ・ "+kinds(a)+" ・ "+day(a.created),"dim"),bad=el("p","","bad"),isNew=told(a)&&a.changed>fresh;
  const act=(text,f)=>btn(text,"chip",async e=>{const b=e.currentTarget;b.disabled=true;bad.textContent="";try{await f()}catch(x){b.disabled=false;bad.textContent=x.message}});
  const send=(m,tail)=>async()=>{try{await change(m,"/api/asks/"+a.id+tail)}finally{load()}},row=(...x)=>el("div",null,"row",...x);
  if(a.state==="done"){const p=frame(a,a.shape==="tall"?"tall":"");if(isNew)p.append(el("i","できました","new"));const b=btn(null,"it",()=>result(a));b.append(p,t,el("small",sub.textContent));return el("div",null,"ask",b)}
  if(a.state==="failed")return el("div",null,"ask",t,sub,el("p","描けませんでした。"+(WHY[a.reason]||WHY.failed),"bad"),bad,row(btn("やり直す","chip",()=>form({ask:a})),act("消す",send("DELETE",""))));
  if(a.state==="cancelled")return el("div",null,"ask",t,sub,el("p","取り消しました。","dim"),bad,row(btn("やり直す","chip",()=>form({ask:a})),act("消す",send("DELETE",""))));
  const say=a.state==="taken"?(D.pc==="closed"?"PC で描いています。PC の界が閉じたようです。開くと続きが分かります。":"PC で描いています…"):D.pc==="refusing"?"待っています。PC が受け取らない設定です。":D.pc==="closed"?"待っています。PC の界が開くと始まります。":Date.now()-a.created>300000&&!asks().some(x=>x.state==="taken")?"待っています。この世界を出した PC の界で、その作品が見つかると始まります。":"待っています…";
  return el("div",null,"ask",t,sub,el("p",say),bad,row(act("取り消す",send("POST","/cancel"))))}
const askable=()=>D.items.filter(x=>world(x)&&x.about.stills);
function irai(){
  const list=asks(),can_=askable(),b=btn("静止画を頼む","go",()=>form({})),off=!live?"つながると頼めます":D.pc==="refusing"?"PC が受け取らない設定です":!can_.length?"頼める世界がありません":"";
  if(off){b.disabled=true;b.textContent=off}
  const last=Math.max(seen,...list.filter(told).map(a=>a.changed));if(live&&last>seen){seen=last;try{localStorage.setItem("kai-asks",last)}catch{}}
  return [head("依頼"),el("p","世界の場所を選ぶと、PC の界が静止画を描いて返します。","dim"),...link(),
    ...(live&&D.pc==="refusing"?[say("PC が受け取らない設定です","PC の界の「スマホへ送る」で「スマホからの依頼を受け取る」を入れると、頼めます。")]
      :live&&D.pc==="closed"?[say("いまは PC の界が閉じています","頼んでおくと、PC の界が開くと始まります。")]:[]),
    ...(live&&!can_.length?[say("頼める世界がありません",D.items.some(world)?"棚の世界は、前の版の界で出したものです。PC の界でもう一度「スマホの窓に出す」と、頼めます。":"PC の界の「撮影」で「スマホの窓に出す」を押すと、その場所を頼めます。")]:[]),
    b,...(list.length?[el("h3","頼んだもの"),...list.map(one),el("p","できた絵は、頼んでから 30 日でスマホから消えます。PC の作品のフォルダには残ります。","dim")]:live?[el("p","まだ何も頼んでいません。","dim")]:[])]}
// 頼む画面。同じ内容の押し直しが 2 件にならないよう、選び直すまで同じ ID を使う
function form({up,place,ask,item}){
  now=null;
  const all=askable(),want=ask?.item??item;let x=all.find(v=>v.id===up||v.item===want),gone=!!(up||want)&&!x;x??=all[0];
  if(!x)return show(el("h2","頼める世界がありません"),el("p","この世界は、棚から外されたか、前の版の界で出したものです。PC の界でもう一度「スマホの窓に出す」と、頼めます。","dim"),shut("閉じる",close));
  let at=ask&&!gone?x.about.places.indexOf(ask.about.place):place,shape=ask?.shape||"tall",quality=ask?.quality||"standard",id=null;
  const lost=ask&&!gone&&at<0;if(gone||!(at>=0&&at<x.about.places.length))at=0;
  const bad=el("p",gone?"選んでいた世界は、棚に無いか、前の版の界で出したものです。":lost?"前と同じ名前の場所はありません。選び直してください。":"","bad"),body=el("div"),send=btn("PC に頼む","go",submit);bad.setAttribute("role","alert");
  const pick=(title,opts,cur,f)=>[el("h3",title),el("div",null,"row",...opts.map(([k,n])=>{const b=btn(n,"chip",()=>{f(k);id=null;bad.textContent="";fill();body.querySelector('[data-k="'+title+'"][aria-pressed=true]')?.focus()});b.dataset.k=title;b.setAttribute("aria-pressed",k===cur);return b}))];
  function fill(){body.replaceChildren(...(all.length>1?pick("世界",all.map(v=>[v.item,v.about.model]),x.item,k=>{x=all.find(v=>v.item===k);at=0}):[el("p",x.about.model+" ・ "+x.about.project,"dim")]),
    ...pick("場所",x.about.places.map((n,i)=>[i,n]),at,k=>at=k),...pick("縦横",Object.entries(SHAPES),shape,k=>shape=k),...pick("画質",Object.entries(QUALITIES),quality,k=>quality=k))}
  async function submit(){
    send.disabled=true;send.textContent="頼んでいます…";bad.textContent="";
    id??="ask_"+[...crypto.getRandomValues(new Uint8Array(16))].map(b=>b.toString(16).padStart(2,"0")).join("");
    try{await change("PUT","/api/asks/"+id,{up:x.id,place:at,shape,quality,...(ask?{retry:ask.id}:{})});close();go("irai");await load()}
    catch(e){bad.textContent=e.message;send.disabled=false;send.textContent="PC に頼む"}}
  fill();
  show(el("h2",ask?"やり直す":"静止画を頼む"),body,el("p","PC で置いたカメラの向きで描きます。窓で見回した向きにはなりません。"+(D.pc==="closed"?" PC の界が開くと始まります。":""),"dim"),bad,send,shut("やめる",close))}
function result(a){
  now=null;const say=el("p","絵を確かめています…","dim"),bad=el("p","","bad"),keep=btn("保存・共有","go",async()=>{
    const x=await picture(a),f=new File([x.blob],"kai-"+a.id.slice(4,12)+".png",{type:"image/png"});
    if(navigator.canShare?.({files:[f]}))try{await navigator.share({files:[f]})}catch(e){if(e.name!=="AbortError")bad.textContent="共有できませんでした。絵を長く押すと保存できます"}
    else{const l=el("a");l.href=x.url;l.download=f.name;l.click()}});
  keep.disabled=true;picture(a).then(x=>{keep.disabled=false;say.textContent=(x.same?"PC の絵と同じ中身です":"絵を受け取りました")+" (SHA-256 "+a.sha256.slice(0,12)+"…)"}).catch(e=>say.textContent=e.message);
  show(frame(a,"full"),el("h2",a.about.place),el("p",a.about.model+" ・ "+kinds(a)+" ・ "+day(a.changed)+" にできた ・ "+mb(a.size),"dim"),say,bad,keep,
    twice("スマホから消す","PC の絵は残る","もう一度押すと消します",async()=>{await change("DELETE","/api/asks/"+a.id);close();await load()}),shut("閉じる",close))}
// 窓の「この場所を頼む」から来たとき
function jump(){const m=/^#irai\/(shf_[0-9a-f]{32})\/([0-7])$/.exec(location.hash);if(!m)return;history.replaceState(null,"","/");go("irai");if(live&&D.pc!=="refusing")form({up:m[1],place:Number(m[2])})}

${inbox}
// ---- 設定 ----
const gl=(()=>{let v;return()=>v??=!!document.createElement("canvas").getContext("webgl2")})();
function settei(){
  const mine=el("div",null,null,li("登録の名前",live?"読んでいます…":"つながると見られます")),room=li("端末の空き","調べています…"),all=Object.values(kept),used=all.reduce((n,x)=>n+x.size,0);
  const show=()=>mine.replaceChildren(li("登録の名前",me.name),li("登録した日",date(me.created)),li("使わないと切れる日",date(me.until)),
    twice("この端末の登録を外す","保存した写しも消えます","もう一度押すと外します",async()=>{await change("DELETE","/api/device");await wipe();try{localStorage.removeItem("kai-was")}catch{}location.reload()}));
  if(me&&live)show();
  if(live)fetch("/api/device").then(r=>r.ok?r.json():Promise.reject()).then(v=>{me=v;show()}).catch(()=>{if(!me)mine.replaceChildren(li("登録の名前","読めませんでした"))});
  (navigator.storage?.estimate?.()??Promise.reject()).then(e=>room.lastChild.textContent="界が使えるのは、あと約 "+mb(Math.max(0,e.quota-e.usage))).catch(()=>room.lastChild.textContent="この端末では分かりません");
  return [head("設定"),
    el("h3","この端末"),mine,
    li("窓の受信箱",live?"AI に 1 回だけ頼む":"接続すると使えます",live?openInbox:null),
    el("h3","接続"),li("預かり先",location.host),li("状態",live?"つながっています":"つながっていません"),li("PC の界",!live?"つながると分かります":{open:"開いています",closed:"閉じています",refusing:"依頼を受け取らない設定です"}[D.pc]||"分かりません"),...(read?[li("一覧を読んだ時刻",day(read))]:[]),again(),
    el("h3","圏外で見るための保存"),...(can?[li("保存したもの",all.length+" 個 ・ "+mb(used)),room,...all.map(x=>twice(x.about.model,mb(x.size)+" ・ 押すと消す","もう一度押すと、端末から消します",async()=>{await forget(x.item);draw()})),
      ...(all.length?[twice("全部消す","棚には残ります","もう一度押すと、"+all.length+" 個を消します",async()=>{for(const x of all)await forget(x.item);draw()})]:[el("p","棚のものを開いて「圏外でも見る」を押すと、ここに並びます。","dim")])]:[el("p","この端末では、圏外用の保存を使えません。","dim")]),
    el("h3","この端末でできること"),li("モデルを回す (WebGPU)",navigator.gpu?"使えます":"使えません。画像で見られます"),li("世界を見回す (WebGL2)",gl()?"使えます":"使えません。平らな画像で見られます"),li("傾きで見回す",window.DeviceOrientationEvent&&matchMedia("(pointer:coarse)").matches?"窓の中で押すと使えます":"使えません"),
    el("h3","このアプリについて"),li("画面の版",VERSION),
    el("p","作品の原本は PC にあり、ここにあるのは写しです。写しは、あなたの Cloudflare に置いた預かり先にあります。開けるのは登録した端末だけですが、中身は Cloudflare からは見える形で置かれます。","dim"),
    el("p","傾きの値は、端末の外へ出しません。まだできないこと: 部屋に原寸で置くこと、動画。","dim")]}

// ---- 詳細 ----
const close=()=>{$("back").hidden=true;$("main").inert=$("nav").inert=false;now=null;draw()};
function show(...x){const c=$("card"),hidden=$("back").hidden;c.replaceChildren(...x);$("back").hidden=false;$("main").inert=$("nav").inert=true;if(hidden){c.scrollTop=0;c.focus({preventScroll:true})}}
const shut=(t,f)=>el("div",null,"shut",btn(t,null,f));
function detail(item,bad){
  const x=D.items.find(v=>v.item===item);if(!x)return close();
  const a=x.about,k=kept[item],same=k?.id===x.id;now=item;
  const act=f=>async e=>{const b=e.currentTarget;b.disabled=true;b.lastChild.textContent="進めています…";let z="";try{await f()}catch(e){z=e.message}if(now===item)detail(item,z)};
  // 圏外で古い写ししか無ければ、それを開く
  const open=el("a",live||k?(world(x)?"中に入る":"開く・回す・コメント"):"圏外では開けません。保存していません","go");if(live||k)open.href="/s/"+(live?x.id:k.id);
  const mine=D.reviews.filter(r=>r.item===item);
  show(pic(x),el("h2",a.model),el("p",a.project+" ・ "+label(x)+(a.note?" ・ "+a.note:""),"dim"),
    ...(world(x)?[el("p","立てる場所: "+a.places.join("・"),"dim")]:[el("dl",null,null,...["X","Y","Z"].map((n,i)=>el("div",null,null,el("dt",n),el("dd",a.size[i].toFixed(2)+" m")))),
      el("p","三角形 "+a.triangles.toLocaleString()+" ・ "+(STATUS[a.status]||a.status),"dim")]),
    ...(k&&!same?[el("p",world(x)?"新しい姿が届いています。この端末にあるのは前の姿です。":"新しい決定版があります。この端末にあるのは r"+k.about.number+" です。","bad")]:[]),
    ...(bad?[el("p",bad,"bad")]:[]),open,
    can?li("圏外でも見る",same?"保存済み。押すと端末から消す":k?"新しいほうを保存し直す ("+mb(x.size)+")":"保存する ("+mb(x.size)+")",act(()=>same?forget(item):keep(x))):li("圏外でも見る","この端末では使えません"),
    li("まとまり",x.group||"なし",()=>group(x)),
    ...(world(x)&&a.stills&&live&&D.pc!=="refusing"?[li("静止画を頼む","PC が描いて返す",()=>form({item:x.item}))]:[]),
    twice("スマホから外す",world(x)?"頼んだ絵も消える。PC の原本は残る":"PC の原本は残る","もう一度押すと外します",async()=>{try{await change("DELETE","/api/shelf/"+x.id)}catch(e){await load();if(now===item)detail(item,e.message);return}D.items=D.items.filter(v=>v!==x);if(can)await forget(item);close()}),
    ...(mine.length?[el("h3","このモデルのレビュー"),...mine.map(review)]:[]),shut("閉じる",close))}
function group(x){
  const i=el("input"),bad=el("p","","bad"),set=async g=>{try{await change("PUT","/api/shelf/"+x.id+"/group",{group:g});x.group=g.trim();detail(x.item)}catch(e){bad.textContent=e.message}};
  i.maxLength=40;i.value=x.group;i.setAttribute("aria-label","まとまりの名前");i.placeholder="例: 車";i.enterKeyHint="done";i.onkeydown=e=>{if(e.key==="Enter"&&!e.isComposing)set(i.value)};
  show(el("h2","まとまり"),el("p",x.about.model,"dim"),el("div",null,"row",...[...new Set(D.items.map(v=>v.group).filter(Boolean))].map(g=>btn(g,"chip",()=>set(g)))),i,bad,
    el("div",null,"row",btn("決める","chip",()=>set(i.value)),btn("まとまりから出す","chip",()=>set(""))),shut("戻る",()=>detail(x.item)))}
$("nav").onclick=e=>{const t=e.target.dataset.t;if(t)go(t)};
$("back").onclick=e=>{if(e.target===$("back"))close()};
addEventListener("keydown",e=>{if(e.key==="Escape"&&!$("back").hidden)close()});
addEventListener("hashchange",()=>{if(D)jump()});addEventListener("online",load);addEventListener("offline",load);document.addEventListener("visibilitychange",()=>{if(!document.hidden&&$("back").hidden&&document.activeElement?.type!=="search")load()});
if(can)navigator.serviceWorker.register("/sw.js").catch(()=>{}).finally(load);else load();
`;
