// この端末の一時受信箱。キャッシュや棚の一覧に内容を渡さない。
export const inbox=String.raw`
const inboxPath="/api/windows";
async function inboxRequest(path,method="GET",v){
  let r;
  try{r=await fetch(inboxPath+path,{method,cache:"no-store",headers:{"content-type":"application/json"},body:JSON.stringify(v)})}
  catch{throw Error("通信が切れました。先に受信箱を読み直して、依頼の状態を確認してください。")}
  if(r.status===401){await wipe();location.reload();throw Error("登録が切れました")}
  const data=await r.json().catch(()=>null);
  if(!r.ok||!data)throw Error(data?.error?.message||"受信箱を読み直してください");
  return data
}
function inboxCode(label,value){
  const code=el("p",value,"code"),tip=el("p","","dim");
  const copy=btn("コピー","chip",async()=>{
    try{await navigator.clipboard.writeText(value);tip.textContent="コピーしました"}
    catch{tip.textContent="番号を長押ししてコピーしてください"}
  });
  return el("div",null,null,el("p",label,"dim"),code,copy,tip)
}
function inboxTitle(w){
  return el("div",null,null,li("作品",w.project),li("世界",w.world),li("世代",String(w.generation)),
    ...w.places.map((p,i)=>li("視点 "+(i+1),p)))
}
function inboxEntry(w){
  const path="/"+w.grant_id,ready=w.state==="ready";
  const state=ready?"届きました":w.state==="open"?"転送中":"送信待ち";
  const link=el("a","窓を開く","go");link.href=inboxPath+path;
  const cancel=twice(ready?"窓を削除":"依頼を取り消す","この端末の窓だけ","もう一度押すと消します",async()=>{
    await inboxRequest(path,"DELETE");await openInbox()
  });
  return el("div",null,"ask",el("strong",state),el("p",(ready?"閲覧":"送信")+"期限 "+day(w.expires),"dim"),inboxTitle(w),
    ...(ready?[link]:[inboxCode("この依頼番号だけを AI に伝えてください",w.grant_id)]),
    el("p","依頼の指紋　"+w.target,"dim code"),cancel)
}
async function openInbox(){
  const status=el("p","この端末の依頼を読んでいます…","dim");
  show(el("h2","窓の受信箱"),status,shut("閉じる",close));
  try{
    const {device_id,windows}=await inboxRequest("");
    if(!status.isConnected||$("back").hidden)return;
    const start=btn("依頼文を貼る","go",()=>pasteTicket(device_id));
    show(el("h2","窓の受信箱"),el("p","AI に端末番号を伝えて、作品と視点を指定した依頼文を受け取ります。"),
      inboxCode("この端末の番号",device_id),start,
      li("受け取り状況",windows.length+" 件 ・ 読み直す",openInbox),
      ...windows.map(inboxEntry),shut("閉じる",close));
    $("card").scrollTop=0
  }catch(e){status.className="bad";status.textContent=e.message}
}
function pasteTicket(device){
  const field=el("textarea"),error=el("p","","bad");
  field.maxLength=8192;field.spellcheck=false;field.autocomplete="off";
  field.setAttribute("aria-label","依頼文");field.placeholder="AI から受け取った依頼文を貼り付け";
  const check=btn("内容を確認する","go",async()=>{
    const ticket=field.value.trim();
    check.disabled=true;
    try{
      const w=await inboxRequest("/preview","POST",{ticket});
      if(!field.isConnected||$("back").hidden)return;
      if(w.device_id!==device)throw Error("端末の登録が替わりました。受信箱を読み直してください");
      confirmTicket(ticket,w)
    }catch(e){error.textContent=e.message;check.disabled=false}
  });
  show(el("h2","窓の依頼文"),el("p","確認するだけでは依頼は成立しません。","dim"),field,error,check,shut("戻る",openInbox));
  $("card").scrollTop=0
}
function confirmTicket(ticket,w){
  const error=el("p","","bad");
  const send=btn("この端末だけに 1 回頼む","go",async()=>{
    send.disabled=true;
    try{
      await inboxRequest("","POST",{ticket});
      if(send.isConnected&&!$("back").hidden)await openInbox()
    }catch(e){error.textContent=e.message}
  });
  show(el("h2","この窓を頼みますか"),inboxTitle(w),
    el("p","受け取る端末　"+w.device_id,"dim code"),el("p","預かり先　"+location.origin,"dim"),
    el("p","依頼の指紋　"+w.target,"dim code"),
    el("p","10 分以内に 1 回だけ、AI がこの端末へ送れます。届いた窓は 24 時間後に消えます。","note"),
    el("p","共有棚と圏外用には残りません。受信箱で取り消せます。","dim"),
    error,send,shut("頼まずに戻る",openInbox));
  $("card").scrollTop=0
}
`;
