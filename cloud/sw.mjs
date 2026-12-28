// 圏外用の部品 (Service Worker)。残すのは、棚の骨組みと一覧、人が「圏外でも見る」を選んだモデルだけ (CONTRACTS §13)
export const sw=`const SHELL="kai-shell",KEEP="kai-keep";
addEventListener("install",()=>skipWaiting());
addEventListener("activate",e=>e.waitUntil(clients.claim()));
// 画面が、いまの一覧か、残しておいた一覧かを見分けるための印
const old=async(c,r)=>{const x=await (await caches.open(c)).match(r);if(!x)return;const h=new Headers(x.headers);h.set("x-kai-saved","1");return new Response(x.body,{status:x.status,headers:h})};
const away=()=>new Response('<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>界</title><body style="background:#141b2b;color:#f1efec;font:16px/1.6 sans-serif;padding:80px 24px"><h1 style="font-size:22px">つながりません</h1><p>圏外用に保存していないので、いまは開けません。電波のある所で、もう一度開いてください。</p><a href="/" style="color:#f1efec">棚へ戻る</a>',{status:503,headers:{"content-type":"text/html; charset=utf-8"}});
async function fresh(e,path){
  try{
    const r=await fetch(e.request,{signal:AbortSignal.timeout(8000)});
    // 登録を外された端末には、何も残さない
    if(r.status===401)await Promise.all([caches.delete(SHELL),caches.delete(KEEP)]);
    else if(r.ok)await (await caches.open(SHELL)).put(path,r.clone());
    return r}
  catch(x){return await old(SHELL,path)||(path==="/"?away():Response.error())}}
async function item(e,path){
  // 住所は送った中身ごとに違うので、保存した写しがあれば、それが正しい中身
  const kept=await old(KEEP,path);if(kept)return kept;
  try{return await fetch(e.request)}catch(x){return e.request.mode==="navigate"?away():Response.error()}}
addEventListener("fetch",e=>{
  const u=new URL(e.request.url);if(e.request.method!=="GET"||u.origin!==location.origin)return;
  if(u.pathname==="/"||u.pathname==="/api/shelf")e.respondWith(fresh(e,u.pathname));
  else if(u.pathname.startsWith("/s/"))e.respondWith(item(e,u.pathname))});
`;
