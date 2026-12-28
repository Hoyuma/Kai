// 棚の画面 (ADR 0016・0017)。作品の名前や説明は、必ず文字として入れる
export const style=`:root{color-scheme:dark;--bg:#141b2b;--up:#202a40;--line:#36425c;--ink:#f1efec;--dim:#b3bbcb;--red:#d9322f;--snow:#e9e6e1}
*{box-sizing:border-box;min-width:0;-webkit-tap-highlight-color:transparent}
body{margin:0;min-height:100dvh;background:var(--bg);color:var(--ink);font:16px/1.6 -apple-system,"Hiragino Sans","Yu Gothic UI",sans-serif}
h1,h2,nav button{font-family:"Hiragino Mincho ProN","Yu Mincho",serif}h1{font-size:30px;line-height:1.2;margin:0 0 4px}h2{font-size:25px;line-height:1.3;margin:14px 0 2px;overflow-wrap:anywhere}h3{font-size:16px;margin:24px 0 8px;overflow-wrap:anywhere}p{margin:4px 0}
button,input{font:inherit;color:inherit}button{min-height:44px;border:0;background:none;padding:0 14px;border-radius:22px}[hidden]{display:none!important}
:focus-visible{outline:2px solid var(--snow);outline-offset:2px}.dim{color:var(--dim);font-size:14px}.bad{color:#f0958b}
main{max-width:720px;margin:auto;padding:calc(env(safe-area-inset-top) + 22px) 16px calc(env(safe-area-inset-bottom) + 90px)}
nav{position:fixed;inset:auto 0 0;display:grid;grid-template-columns:repeat(3,1fr);background:var(--bg);border-top:1px solid var(--line);padding:0 8px env(safe-area-inset-bottom)}
nav button{color:var(--dim);font-size:19px;min-height:54px;border-radius:0}nav button[aria-current=true]{color:var(--ink);box-shadow:inset 0 3px var(--red)}
.row{display:flex;flex-wrap:wrap;gap:8px;margin:14px 0 4px}.chip{border:1px solid var(--line);background:var(--up)}.chip[aria-pressed=true]{background:var(--snow);color:#182036}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:18px 12px}.it{display:flex;flex-direction:column;align-items:stretch;justify-content:flex-start;padding:0;border-radius:4px;text-align:left;line-height:1.4}
.pic{display:block;width:100%;aspect-ratio:4/3;object-fit:cover;border-radius:6px;background:#2a2e31}.it strong,.it small{display:block;overflow-wrap:anywhere}.it strong{margin-top:7px}.it small{font-size:13px;color:var(--dim)}
.li{display:flex;justify-content:space-between;align-items:center;gap:12px;border-top:1px solid var(--line);min-height:52px;width:100%;text-align:left;border-radius:0;padding:8px 0;color:inherit;text-decoration:none}.li span{overflow-wrap:anywhere}.li span:last-child{color:var(--dim);font-size:14px;text-align:right}
#back{position:fixed;inset:0;background:#0b101cb8;display:flex;align-items:flex-end;justify-content:center}#card{background:var(--up);width:100%;max-width:720px;max-height:90dvh;overflow-y:auto;border-radius:18px 18px 0 0;padding:18px 18px calc(env(safe-area-inset-bottom) + 22px)}
dl{display:grid;grid-template-columns:repeat(3,1fr);gap:8px;margin:14px 0}dt{font-size:13px;color:var(--dim)}dd{margin:0;font-size:19px;font-variant-numeric:tabular-nums}
.go{display:grid;place-items:center;width:100%;min-height:50px;border-radius:25px;margin:14px 0;background:var(--red);color:#fff;font-weight:700;text-decoration:none}
input{width:100%;min-height:48px;padding:0 14px;border-radius:10px;border:1px solid var(--line);background:var(--bg)}`;

export const script=`"use strict";
const $=i=>document.getElementById(i),KEEP="kai-keep";
const el=(t,text,cls,...kids)=>{const e=document.createElement(t);if(text!=null)e.textContent=text;if(cls)e.className=cls;e.append(...kids);return e};
const btn=(text,cls,f)=>{const b=el("button",text,cls);b.onclick=f;return b};
const li=(a,b,f)=>{const x=f?btn(null,"li",f):el("div",null,"li");x.append(el("span",a),el("span",b));return x};
const day=t=>new Date(t).toLocaleString("ja-JP",{dateStyle:"short",timeStyle:"short"});
const STATUS={pass:"検証 合格",fail:"検証 不合格",unverified:"一部未検証"};
let D=null,kept={},saved=false,tab="tana",kind="すべて",now=null,trouble="";
const can="serviceWorker" in navigator&&"caches" in self;

// ---- 圏外用の写し ----
const cache=()=>caches.open(KEEP),mark=item=>"/kept/"+item;
async function readKept(){kept={};if(!can)return;const c=await cache();
  for(const q of await c.keys()){const m=/^\\/kept\\/([0-9a-f]{64})$/.exec(new URL(q.url).pathname);if(m)kept[m[1]]=await (await c.match(q)).json()}}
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
    throw Error(e.name==="QuotaExceededError"?"端末の空きが足りません":"保存できませんでした。電波のある所でもう一度押してください")}}

// 初めて開いたときは、部品 (sw) が動く前に読まれている。すぐ圏外になっても棚が開くよう、骨組みと一覧を残しておく
async function first(r){const c=await caches.open("kai-shell");if(!await c.match("/api/shelf"))await c.put("/api/shelf",r);
  if(!await c.match("/")){const h=await fetch("/");if(h.ok)await c.put("/",h)}}

// ---- 通信 ----
async function load(){
  try{
    const r=await fetch("/api/shelf");
    if(r.status===401){if(can)await Promise.all([caches.delete(KEEP),caches.delete("kai-shell")]);location.reload();return}
    if(!r.ok)throw 0;
    const copy=r.clone();D=await r.json();saved=r.headers.has("x-kai-saved");if(can&&!saved)await first(copy).catch(()=>{});trouble="";await readKept();if(!saved)await prune()}
  catch{await readKept();saved=true;trouble=D?"":"一覧を読めませんでした。電波を確かめてください";D??={shelf:true,items:Object.values(kept),reviews:[]}}
  draw()}
async function change(method,path,body){
  let r;try{r=await fetch(path,{method,headers:{"content-type":"application/json"},body:JSON.stringify(body??{})})}catch{throw Error("つながりませんでした。電波のある所でもう一度押してください")}
  if(!r.ok)throw Error((await r.json().catch(()=>null))?.error?.message||"変えられませんでした")}

// ---- 画面 ----
const pic=x=>{if(!x.cover)return el("span",null,"pic");const i=el("img",null,"pic");i.alt="";i.loading="lazy";i.onerror=()=>i.replaceWith(el("span",null,"pic"));i.src="/s/"+x.id+"/cover";return i};
const review=r=>{const a=li(r.title,day(r.expires)+" まで");const l=el("a",null,"li",...a.childNodes);l.href="/r/"+r.id;return l};
const label=x=>"決定版 r"+x.about.number;
function draw(){
  const m=$("main"),out=[];
  for(const b of $("nav").children)b.setAttribute("aria-current",b.dataset.t===tab);
  if(tab!=="tana"){m.replaceChildren(el("h1",tab==="mado"?"窓":"依頼"),el("p","未実装です。",null),el("p",tab==="mado"?"世界の中を見回す画面を、次の段で作ります。":"PC に動画を頼む画面を、窓の後の段で作ります。","dim"));return}
  out.push(el("h1","棚"),el("p","決定版だけが並ぶ。途中の版は PC にある。","dim"));
  if(saved)out.push(el("p",trouble||"圏外です。最後に読んだ一覧を出しています。","dim"));
  if(D.shelf===false)out.push(el("p","モデルの置き場所がまだ用意されていません。レビューは見られます。","dim"));
  out.push(el("div",null,"row",...["すべて","モデル","レビュー"].map(k=>{const b=btn(k,"chip",()=>{kind=k;draw()});b.setAttribute("aria-pressed",k===kind);return b})));
  const items=kind==="レビュー"?[]:D.items,reviews=kind==="モデル"?[]:D.reviews;
  for(const g of [...new Set(items.map(x=>x.group))].sort((a,b)=>!a-!b||a.localeCompare(b,"ja")))
    out.push(el("h3",g||"まとまりなし"),el("div",null,"grid",...items.filter(x=>x.group===g).map(x=>{const b=btn(null,"it",()=>detail(x.item));
      b.append(pic(x),el("strong",x.about.model),el("small","モデル ・ "+label(x)),el("small",x.about.project+(kept[x.item]?" ・ 保存済み":"")));return b})));
  if(reviews.length)out.push(el("h3","届いているレビュー"),...reviews.map(review));
  if(!items.length&&!reviews.length)out.push(el("p","まだ何もありません。PC の界で決定版を決めて、棚へ送ってください。","dim"));
  m.replaceChildren(...out)}
const close=()=>{$("back").hidden=true;now=null;draw()};
function show(...x){$("card").replaceChildren(...x);$("back").hidden=false}
function detail(item,bad){
  const x=D.items.find(v=>v.item===item);if(!x)return close();
  const a=x.about,k=kept[item],same=k?.id===x.id,first=now!==item;now=item;
  const act=f=>async e=>{const b=e.currentTarget;b.disabled=true;b.lastChild.textContent="進めています…";let why="";try{await f()}catch(z){why=z.message}if(now===item)detail(item,why)};
  // 圏外で古い写ししか無ければ、それを開く
  const id=saved&&k?k.id:x.id,open=el("a",saved&&!k?"圏外では開けません":"開く・回す・コメント","go");if(!saved||k)open.href="/s/"+id;
  let sure=false;
  const off=li("スマホから外す","PC の原本は残る",async e=>{if(!sure){sure=true;off.lastChild.textContent="もう一度押すと外します";off.lastChild.className="bad";return}
    e.currentTarget.disabled=true;try{await change("DELETE","/api/shelf/"+x.id);D.items=D.items.filter(v=>v!==x);if(can)await forget(item);close()}catch(z){await load();detail(item,z.message)}});
  const mine=D.reviews.filter(r=>r.item===item);
  show(pic(x),el("h2",a.model),el("p",a.project+" ・ "+label(x)+(a.note?" ・ "+a.note:""),"dim"),
    el("dl",null,null,...["X","Y","Z"].map((n,i)=>el("div",null,null,el("dt",n),el("dd",a.size[i].toFixed(2)+" m")))),
    el("p","三角形 "+a.triangles.toLocaleString()+" ・ "+(STATUS[a.status]||a.status),"dim"),
    ...(k&&!same?[el("p","新しい決定版があります。この端末にあるのは r"+k.about.number+" です。","bad")]:[]),
    ...(bad?[el("p",bad,"bad")]:[]),open,
    can?li("圏外でも見る",same?"この端末に保存済み。押すと消す":k?"新しい版を保存し直す":"保存する ("+(x.size/1e6).toFixed(1)+" MB)",act(()=>same?forget(item):keep(x))):li("圏外でも見る","この端末では使えません"),
    li("まとまり",x.group||"なし",()=>group(x)),off,
    ...(mine.length?[el("h3","このモデルのレビュー"),...mine.map(review)]:[]),btn("閉じる","chip",close));
  if(first)$("card").scrollTop=0}
function group(x){
  const i=el("input"),bad=el("p","","bad"),set=async g=>{try{await change("PUT","/api/shelf/"+x.id+"/group",{group:g});x.group=g.trim();detail(x.item)}catch(e){bad.textContent=e.message}};
  i.maxLength=40;i.value=x.group;i.setAttribute("aria-label","まとまりの名前");i.placeholder="例: 車";
  show(el("h2","まとまり"),el("p",x.about.model,"dim"),el("div",null,"row",...[...new Set(D.items.map(v=>v.group).filter(Boolean))].map(g=>btn(g,"chip",()=>set(g)))),i,bad,
    el("div",null,"row",btn("決める","chip",()=>set(i.value)),btn("まとまりから出す","chip",()=>set("")),btn("戻る","chip",()=>detail(x.item))))}
$("nav").onclick=e=>{const t=e.target.dataset.t;if(t&&D){tab=t;draw()}};
$("back").onclick=e=>{if(e.target===$("back"))close()};
addEventListener("keydown",e=>{if(e.key==="Escape"&&!$("back").hidden)close()});
addEventListener("online",load);document.addEventListener("visibilitychange",()=>{if(!document.hidden&&$("back").hidden)load()});
if(can)navigator.serviceWorker.register("/sw.js").catch(()=>{}).finally(load);else load();
`;
