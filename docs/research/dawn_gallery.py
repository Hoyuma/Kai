"""Generate the local study viewer. Use only files produced by this study."""
from dawn_cut import *
from html import escape

def viewer(root):
    film=root/"edit/Alpenglow.mp4"
    stage=root/"stage"
    project=stage/TITLE
    with av.open(str(film)) as v:
        sheet=Image.new("RGB",(4*400,6*190),(16,24,33))
        for i,f in zip(range(522),v.decode(video=0),strict=True):
            assert f.pts*f.time_base*24==i
            if i==100:
                f.to_image().save(root/"cover.jpg",quality=94)
            if i%22==0:
                j=i//22
                px,py=j%4*400,j//4*190
                sheet.paste(f.to_image().resize((400,168)),(px,py))
                ImageDraw.Draw(sheet).text((px+6,py+170),str(i))
        sheet.save(root/"cuts.jpg",quality=94)
    def still(key):
        return (project/read(root/"focus"/(key+".json"))["result"]["path"]).relative_to(root).as_posix()
    def compare(title,before,after,a,b,caption):
        return f"""<section><h2>{title}</h2><p>{caption}</p><div class="duo">
        <img src="{after}" alt="{b}"><img class="before" src="{before}" alt="{a}">
        <b>{a}</b><b>{b}</b></div><input aria-label="{title}の比較" type="range" min="0" max="100" value="50"
        oninput="this.previousElementSibling.style.setProperty('--split',this.value+'%')"></section>"""
    html="""<!doctype html><html lang="ja"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>薄明の雪稜　KAI-SM02</title>
<style>
*{box-sizing:border-box}body{background:#0b121c;color:#eee8de;font:16px/1.8 'Yu Gothic UI',sans-serif;margin:0}
main{max-width:1280px;margin:auto;padding:4vw}header{display:flex;align-items:center;gap:24px;justify-content:space-between}
h1,h2{font-family:'Yu Mincho',serif;font-weight:500;letter-spacing:.08em;margin:.12em 0}
h1{font-size:clamp(32px,5vw,72px)}h2{font-size:clamp(19px,2vw,31px);margin-top:24px}
small,b,a{color:#f1b181;letter-spacing:.09em}a{text-underline-offset:5px}
img,video,input{width:100%;display:block;accent-color:#eaa376}video{background:#040811}
.grid{display:grid;grid-template-columns:1fr 1fr;gap:0 24px}p{color:#bdc7d0;margin:6px 0 17px}
.duo{position:relative;--split:50%}.before{position:absolute;inset:0;clip-path:inset(0 calc(100% - var(--split)) 0 0)}
.duo:after{content:'';position:absolute;top:0;height:100%;left:var(--split);width:1px;background:white}
b{position:absolute;padding:3px 11px;top:9px;left:10px;background:#10141bd9;font-size:13px}b+b{left:auto;right:10px}
input{margin:9px 0 20px}footer{margin-top:26px;border-top:1px solid #354457;padding-top:20px}
@media(max-width:750px){.grid{display:block}header{display:block}p{font-size:14px}}
</style><main><small>界　/　KAI-SM02　　　　世代 17</small>
<header><h1>薄明の雪稜</h1><p>21.75 秒　・　24 fps　・　無音</p></header>
<video controls preload="metadata" poster="cover.jpg" src="edit/Alpenglow.mp4"></video>
<p>東の空、打ち込む音のない一瞬、雪に残る跡。主映像は界で撮影し、カット別に画枠と色を調整しました。
<a href="cuts.jpg">カット一覧</a>　<a href="edit/Alpenglow.mp4">本編を開く</a></p>"""
    html+=compare("同じ尾根に朝が来る","ab/day-10.png","ab/dawn-10.png","昼　34°","朝　6°",
                  "同じカメラ、1.5 秒、露出 3.25 EV。スライダーで切り替えます。比較画像は色調整前です。")
    html+='<div class="grid">'
    for row in [
        ("霞と稜線","ab/clear-11.png","ab/dawn-11.png","なし","視程 6.5 km","光の方向を固定。遠い峰と手前の峰の色に注目。"),
        ("斜面の着霜","look/bare5.png","look/rime5.png","岩","霜・雪","上向きの斜面と風下に積もるよう材質を分けました。"),
        ("編地と青氷","stage/shot6.png","pbr/shot6.png","下見","表面を追加","輪郭は実形状。編み目と層は色・法線・粗さで表現。"),
        ("朝日の向き","ab/reverse-07.png","ab/dawn-07.png","−76°","76°","同じ時刻、動かしたのは太陽の方位のみ。"),
        ("ピントの移動",still("wool"),still("ice"),"0.69 m","1.14 m","Cycles、60 mm、F3.5。ピントを手前から奥へ。"),
        ("照り返し","ab/dark-08.png","ab/dawn-08.png","低反射","積雪を想定","地表の反射率だけを変えた近似です。"),
        ("同じ空と太陽",*(str((project/read(root/"focus/pinhole.json")["result"][k]).relative_to(root).as_posix()) for k in ("kai_path","path")),"界","Cycles","霞なし。同じ画角でも陰の明るさに差があります。"),
        ("Unreal への転送","ab/dawn-10.png","mrq.png","界","MRQ","照明と露出は異なります。峰の位置・輪郭を比べてください。")]:
        html+=compare(*row)
    side=(project/read(root/"edit/side.json")["path"]).relative_to(root).as_posix()
    for title,src in [("別角度　接点",side),("昼と朝、下書きと高画質","ab/compare.mp4"),("編地の前後","ab/weave.mp4"),
                      ("合焦距離の移動　1/4 速","rack/rack-x4.mp4"),("合成試験　雪質・風と跡","fx/plates/contact.mp4")]:
        html+=f'<section><h2>{title}</h2><video controls preload="metadata" src="{src}"></video></section>'
    html+='<section><h2>鋼の反射</h2><img src="'+still("steel")+'"></section></div>'
    html+='<h2>光への応答</h2><p>左から雪、白い樹脂、織物、金属。上から太陽高度と方位は 33° / 54°、33° / −54°、8° / 54°。</p><div class="grid">'
    for sun in ["33-54","33--54","8-54"]:
        for i in range(2):
            html+=f'<img src="response/probe-{sun}-{i}.png">'
    html+='</div><footer><a href="lod/comparison/index.html">植生と輪郭の実験</a>　<a href="measured.json">画素の測定結果</a>　<a href="sun-check.json">UE 検査</a><p>試作映像です。格子の境界、端の切れ方、手のない道具、樹木の切替に課題が残ります。連続する粒の検査は別の合成作品です。</p></footer></main></html>'
    with (root/"index.html").open("x",encoding="utf8") as f:
        f.write(html)
    for key in ("src","href","poster"):
        for t in html.split(key+'="')[1:]:
            assert (root/t.split('"')[0]).is_file(),t[:75]


if __name__=="__main__":
    viewer(Path(sys.argv[1]))
