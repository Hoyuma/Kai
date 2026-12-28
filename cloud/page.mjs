// 登録・棚の骨組み・終了の画面。レビューの画面そのものは PC の界が作って送る
import {script,style as shelf} from './app.mjs';
const esc=s=>String(s).replace(/[&<>"']/g,c=>`&#${c.charCodeAt(0)};`);
const style=`:root{color-scheme:dark}*{box-sizing:border-box}
body{margin:0;min-height:100dvh;background:#141b2b;color:#f1efec;font:16px/1.6 -apple-system,"Hiragino Sans","Yu Gothic UI",sans-serif;padding:calc(env(safe-area-inset-top) + 24px) 20px calc(env(safe-area-inset-bottom) + 24px)}
main{max-width:520px;margin:auto}h1{font-size:22px;margin:0 0 8px}p{color:#b3bbcb;margin:8px 0}
input,button,a.r{width:100%;min-height:52px;border-radius:10px;border:1px solid #36425c;background:#202a40;color:inherit;font:inherit}
input{font-size:26px;letter-spacing:.18em;text-align:center;text-transform:uppercase;margin:16px 0 10px}
button{background:#d9322f;color:#fff;border:0;border-radius:26px;font-weight:700}button:disabled{opacity:.5}
a.r{display:block;text-decoration:none;padding:10px 14px;margin:10px 0}a.r small{display:block;color:#b3bbcb}#bad{color:#f0958b;min-height:1.6em}
:focus-visible{outline:2px solid #e9e6e1;outline-offset:2px}`;
const wrap=(title,body,css=style)=>`<!doctype html>
<html lang="ja"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"><meta name="theme-color" content="#141b2b"><meta name="apple-mobile-web-app-title" content="界 - Kai -"><link rel="apple-touch-icon" href="/icon.png"><link rel="icon" href="/icon.png"><title>${title}</title><style>${css}</style></head><body>${body}</body></html>`;
const day=t=>new Date(t+9*3600_000).toISOString().slice(0,16).replace('T',' ');

export function page(kind,rows=[]){
  if(kind==='pair')return wrap('界 端末の登録',`<main><h1>この端末を登録</h1><p id="was" hidden>前の登録が切れたか、PC で外されました。圏外用の写しは、この端末から消しました。PC の作品はそのままです。</p><p>PC の界で「スマホ」を開き、「登録コードを出す」を押すと出る 8 文字を入れてください。</p>
<form id="f"><label for="c" hidden>登録コード</label><input id="c" autocomplete="one-time-code" autocapitalize="characters" autocorrect="off" spellcheck="false" maxlength="9" placeholder="ABCD-EFGH" required><p id="bad" role="alert"></p><button id="go">登録する</button></form>
<script>
// 前に使えていたことは、この端末だけが覚えている。預かり先の答えは、未登録の相手と同じ
try{document.getElementById("was").hidden=!localStorage.getItem("kai-was")}catch{}
const f=document.getElementById("f"),bad=document.getElementById("bad"),go=document.getElementById("go");
f.addEventListener("submit",async e=>{e.preventDefault();go.disabled=true;bad.textContent="";
  const name=/iPhone/.test(navigator.userAgent)?"iPhone":/iPad/.test(navigator.userAgent)?"iPad":/Android/.test(navigator.userAgent)?"Android":"ブラウザ";
  try{const r=await fetch("/api/pair",{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify({code:document.getElementById("c").value,name})});
    if(r.ok)return location.reload();bad.textContent=(await r.json()).error.message}
  catch{bad.textContent="つながりませんでした。もう一度お試しください"}
  go.disabled=false});
</script></main>`);
  if(kind==='gone')return wrap('界 レビュー',`<main><h1>いまは見られません</h1><p>期限が切れたか、外されたか、新しいものに替わりました。</p><a class="r" href="/">棚を見る</a></main>`);
  // 棚の中身は、開いてから script が読む。その前と、script が動かないときのために、レビューの一覧だけは入れておく
  return wrap('界',`<main id="main"><header><h1>棚</h1></header><h3>届いているレビュー</h3>${rows.length?rows.map(r=>`<a class="li" href="/r/${r.id}"><span>${esc(r.title)}</span><span>${day(r.expires)} まで</span></a>`).join(''):'<p>いまはありません。</p>'}</main>
<nav id="nav"><button data-t="mado">窓</button><button data-t="tana" aria-current="true">棚</button><button data-t="irai">依頼</button></nav>
<div id="back" hidden><div id="card" role="dialog" aria-modal="true" aria-label="詳細" tabindex="-1"></div></div><script>${script}</script>`,shelf);
}
