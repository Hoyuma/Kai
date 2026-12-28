// 送れたら空、送れなければ理由を返す
D.send=async text=>{
  try{const r=await fetch(location.pathname+"/reply",{method:"POST",headers:{"content-type":"application/json"},body:text,signal:AbortSignal.timeout(60000)});
    if(r.ok)return "";const v=await r.json().catch(()=>null);return (v?.error?.message||"送れませんでした")+"。コメントは残っています"}
  catch{return "つながりませんでした。コメントは残っています。電波を確かめるか、下の「返事をコピー」を使ってください"}};
