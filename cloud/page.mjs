// 登録・一覧・終了の画面。レビューの画面そのものは PC の界が作って送る
const esc=s=>String(s).replace(/[&<>"']/g,c=>`&#${c.charCodeAt(0)};`);
const style=`:root{color-scheme:dark}*{box-sizing:border-box}
body{margin:0;min-height:100dvh;background:#1b1e21;color:#e4e8ec;font:16px/1.6 -apple-system,"Hiragino Sans","Yu Gothic UI",sans-serif;padding:calc(env(safe-area-inset-top) + 24px) 20px calc(env(safe-area-inset-bottom) + 24px)}
main{max-width:520px;margin:auto}h1{font-size:22px;margin:0 0 8px}p{color:#9aa3ad;margin:8px 0}
input,button,a.r{width:100%;min-height:52px;border-radius:10px;border:1px solid #3a4046;background:#24282c;color:inherit;font:inherit}
input{font-size:26px;letter-spacing:.18em;text-align:center;text-transform:uppercase;margin:16px 0 10px}
button{background:#57b3c9;color:#0c1b20;border:0;font-weight:700}button:disabled{opacity:.5}
a.r{display:block;text-decoration:none;padding:10px 14px;margin:10px 0}a.r small{display:block;color:#9aa3ad}#bad{color:#e28277;min-height:1.6em}
:focus-visible{outline:2px solid #57b3c9;outline-offset:2px}`;
const wrap=(title,body)=>`<!doctype html>
<html lang="ja"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"><meta name="theme-color" content="#1b1e21"><meta name="apple-mobile-web-app-title" content="界 - Kai -"><link rel="apple-touch-icon" href="/icon.png"><link rel="icon" href="/icon.png"><title>${title}</title><style>${style}</style></head><body><main>${body}</main></body></html>`;
const day=t=>new Date(t+9*3600_000).toISOString().slice(0,16).replace('T',' ');

export function page(kind,rows=[]){
  if(kind==='pair')return wrap('界 端末の登録',`<h1>この端末を登録</h1><p>PC の界で「スマホ」を開き、「登録コードを出す」を押すと出る 8 文字を入れてください。</p>
<form id="f"><label for="c" hidden>登録コード</label><input id="c" autocomplete="one-time-code" autocapitalize="characters" autocorrect="off" spellcheck="false" maxlength="9" placeholder="ABCD-EFGH" required><p id="bad" role="alert"></p><button id="go">登録する</button></form>
<script>
const f=document.getElementById("f"),bad=document.getElementById("bad"),go=document.getElementById("go");
f.addEventListener("submit",async e=>{e.preventDefault();go.disabled=true;bad.textContent="";
  const name=/iPhone/.test(navigator.userAgent)?"iPhone":/iPad/.test(navigator.userAgent)?"iPad":/Android/.test(navigator.userAgent)?"Android":"ブラウザ";
  try{const r=await fetch("/api/pair",{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify({code:document.getElementById("c").value,name})});
    if(r.ok)return location.reload();bad.textContent=(await r.json()).error.message}
  catch{bad.textContent="つながりませんでした。もう一度お試しください"}
  go.disabled=false});
</script>`);
  if(kind==='gone')return wrap('界 レビュー',`<h1>このレビューは見られません</h1><p>期限が切れたか、PC で取り消されました。</p><a class="r" href="/">届いているレビューを見る</a>`);
  return wrap('界 レビュー',`<h1>届いているレビュー</h1>${rows.length?rows.map(r=>`<a class="r" href="/r/${r.id}">${esc(r.title)}<small>${day(r.expires)} まで</small></a>`).join(''):'<p>いまはありません。</p>'}`);
}
