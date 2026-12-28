// 窓のブラウザ試験。ランタイムとテストの依存を分け、PC の作品は開かない。
const assert=require("node:assert/strict");
const fs=require("node:fs");
const path=require("node:path");
const photos=["front","back","valley"].map(name=>"data:image/jpeg;base64,"+fs.readFileSync(path.join(__dirname,name+".jpg")).toString("base64"));
const source=fs.readFileSync(path.join(__dirname,"../../../crates/kai-core/assets/window.html"),"utf8");
const url="https://kai.test/s/shf_"+"a".repeat(32);

async function test({chromium}){
  const browser=await chromium.launch({channel:"msedge",args:["--use-angle=swiftshader","--enable-unsafe-swiftshader"]});
  try{
    const page=await browser.newPage({viewport:{width:402,height:874},isMobile:true,hasTouch:true,reducedMotion:"reduce"});
    page.setDefaultTimeout(10000);
    const errors=[];
    page.on("pageerror",err=>{console.error(err);errors.push(err.message)});
    // 同梱の絵の中心を切り出して 1536 px の試験画像にする。方向間の継ぎ目は対象外。
    const places=await page.evaluate(async pics=>{
      const a=[],c=document.createElement("canvas");
      c.width=c.height=1536;
      for(const [n,flat] of pics.entries()){
        const i=new Image();i.src=flat;await i.decode();
        const d=Math.min(i.width,i.height);
        c.getContext("2d").drawImage(i,(i.width-d)/2,(i.height-d)/2,d,d,0,0,1536,1536);
        a.push({name:["正面の低い位置","後ろ姿と山","谷の見晴らし"][n],pitch:0,flat,faces:Array(6).fill(c.toDataURL("image/jpeg",.76))});
      }
      return a;
    },photos);
    const html=source.replace("/*KAI_DATA*/",()=>JSON.stringify({world:"雪山の道路",project:"見本",places}));
    await page.route("**/*",r=>r.request().url()===url?r.fulfill({contentType:"text/html; charset=utf-8",body:html}):r.abort());
    await page.addInitScript(()=>{
      window.sizes=[];window.active=0;window.peak=0;window.textures=new Set();
      const decode=HTMLImageElement.prototype.decode;
      HTMLImageElement.prototype.decode=async function(){
        peak=Math.max(peak,++active);
        try{
          if(window.pause){window.pause=false;await new Promise(resolve=>window.resume=resolve)}
          await decode.call(this);
        }finally{--active}
      };
      const proto=WebGL2RenderingContext.prototype;
      const {texImage2D,createTexture,deleteTexture,getParameter}=proto;
      const {drawArrays,getError}=proto;
      proto.drawArrays=function(...args){
        if(window.failDraw){
          window.failDraw=false;window.errorPending=true;
          return;
        }
        drawArrays.apply(this,args);
      };
      proto.getError=function(){
        if(window.errorPending){window.errorPending=false;return this.OUT_OF_MEMORY}
        return getError.call(this);
      };
      proto.getParameter=function(p){
        if(window.limit&&p===this.MAX_CUBE_MAP_TEXTURE_SIZE)return window.limit;
        return getParameter.call(this,p);
      };
      proto.createTexture=function(){
        const t=createTexture.call(this);textures.add(t);
        if(textures.size>1)throw Error("2 places allocated");
        return t;
      };
      proto.deleteTexture=function(t){textures.delete(t);deleteTexture.call(this,t)};
      proto.texImage2D=function(...args){
        const w=args.at(-1).width;sizes.push(w);
        if(w>window.maxSide)throw Error("GPU allocation");
        texImage2D.apply(this,args);
      };
      addEventListener("webglcontextlost",()=>textures.clear(),true);
    });
    const wait=()=>page.waitForSelector("#gl.on");
    const mode=page.locator("#mode");
    const choose=async value=>{await mode.selectOption(value);if(value!=="0")await wait()};
    const size=async n=>assert.deepEqual(await page.evaluate(()=>sizes.slice(-6)),Array(6).fill(n));
    const shot=async name=>{
      if(process.argv.includes("--shots"))await page.screenshot({path:path.join(__dirname,"../screens/"+name+".jpg"),quality:90});
    };
    const layout=async (w,h,inset=16)=>{
      await page.setViewportSize({width:w,height:h});
      await page.evaluate(n=>document.documentElement.style.cssText="--l:"+n+"px;--r:"+n+"px",inset);
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      const result=await page.evaluate(n=>{
        const issues=[];
        const rects=[...document.querySelectorAll(".top a,#places,#acts button,#mode")].map(x=>x.getBoundingClientRect()).filter(r=>r.width);
        for(const r of rects){
          if(r.x<n-1||r.right>innerWidth-n+1||r.bottom>innerHeight||r.width<44||r.height<44)issues.push(r.toJSON());
          if(rects.some(t=>r!==t&&t.left<r.right&&r.left<t.right&&t.top<r.bottom&&r.top<t.bottom))issues.push("overlap");
        }
        return issues;
      },inset);
      assert.deepEqual(result,[],"layout "+w+" "+JSON.stringify(result));
    };
    await page.goto(url);await wait();await size(1024);await layout(402,874);
    await shot("phone-world");
    await page.locator("#view").press("ArrowRight");
    await page.locator("#view").press("+");
    const orientation=()=>page.evaluate(()=>[yaw,pitch,fov]);
    const view=await orientation();assert.notEqual(view[0],0);assert.ok(view[2]<80);
    await choose("1536");await size(1536);
    await choose("512");await size(512);assert.deepEqual(await orientation(),view);
    await page.locator("#home").tap();assert.deepEqual(await orientation(),[0,0,80]);
    // 実機のセンサーは使わず、2 本指と傾きの入力を流す。
    const cdp=await page.context().newCDPSession(page);
    const touch=(type,xs)=>cdp.send("Input.dispatchTouchEvent",{type,touchPoints:xs.map((x,id)=>({x,y:360,id}))});
    await touch("touchStart",[150,250]);await touch("touchMove",[100,300]);await touch("touchEnd",[]);
    assert.ok((await orientation())[2]<80);
    await page.evaluate(()=>DeviceOrientationEvent.requestPermission=async()=>"denied");
    await page.locator("#tilt").tap();
    await page.waitForFunction(()=>$("say").textContent.includes("傾きを使えません"));
    assert.equal(await page.locator("#tilt").getAttribute("aria-pressed"),"false");
    await page.evaluate(()=>DeviceOrientationEvent.requestPermission=async()=>"granted");
    await page.locator("#tilt").tap();
    await page.waitForSelector("#tilt[aria-pressed=true]");
    await page.evaluate(()=>dispatchEvent(new DeviceOrientationEvent("deviceorientation",{alpha:0,beta:90,gamma:0})));
    assert.ok(await page.evaluate(()=>tilt!==null));
    await choose("0");assert.ok(await page.evaluate(()=>tilt===null));
    assert.equal(await page.locator("#tilt").getAttribute("aria-pressed"),"false");
    await choose("512");
    await layout(320,568);await layout(360,720);await layout(568,320,44);await layout(874,402,54);
    await page.locator("#places button").nth(1).tap();await wait();
    await shot("phone-world-light");
    await page.evaluate(()=>{window.pause=true;chips[0].click()});
    await page.waitForFunction(()=>window.resume!==undefined);
    await page.evaluate(()=>{for(const i of [1,0,1,2])chips[i].click();resume()});await wait();
    assert.equal(await page.locator("#where").textContent(),places[2].name);
    assert.match(await page.locator("#ask").getAttribute("href"),/\/2$/);
    assert.equal(await page.evaluate(()=>peak),1);
    // 手元の HTML のまま回線を切る。圏外からの再起動とは別。
    await page.context().setOffline(true);
    await page.evaluate(()=>{window.limit=512;sizes.length=0});
    await choose("1536");await size(512);
    assert.deepEqual(await page.evaluate(()=>sizes),Array(6).fill(512));
    await page.evaluate(()=>{window.limit=0;window.maxSide=512});
    await choose("1536");await size(512);assert.equal(await mode.inputValue(),"512");
    await page.evaluate(()=>window.maxSide=0);
    await mode.selectOption("1024");await page.waitForSelector("body.plain");
    assert.equal(await page.evaluate(()=>textures.size),0);
    assert.ok(await page.locator("#flat").isVisible());
    await page.evaluate(()=>window.maxSide=1536);
    await choose("1024");
    // 初回の描画後に、コンテキストを失わず画面の再確保と拡大で順にエラー。
    await page.evaluate(()=>window.failDraw=true);
    await page.setViewportSize({width:402,height:874});
    await page.waitForFunction(()=>ready&&mode.value==="512",null,{timeout:3000});
    await size(512);
    await page.evaluate(()=>window.failDraw=true);
    await page.locator("#view").press("+");
    await page.waitForSelector("body.plain");
    assert.equal(await page.evaluate(()=>textures.size),0);
    assert.equal(await page.evaluate(()=>G.g.isContextLost()),false);
    assert.match(await page.locator("#ask").getAttribute("href"),/\/2$/);
    assert.match(await page.locator("#say").textContent(),/静止画/);
    await choose("1024");
    await page.evaluate(()=>{window.loss=G.g.getExtension("WEBGL_lose_context");loss.loseContext()});
    await page.waitForSelector("body.plain");
    await page.evaluate(()=>loss.restoreContext());await wait();await size(512);
    await choose("0");assert.equal(await page.evaluate(()=>textures.size),0);
    await page.evaluate(()=>loss.loseContext());await page.waitForSelector("#quality",{state:"hidden"});
    await page.evaluate(()=>loss.restoreContext());await page.waitForSelector("#quality");
    assert.equal(await mode.inputValue(),"0");
    await page.context().setOffline(false);
    await page.addInitScript(()=>{HTMLCanvasElement.prototype.getContext=()=>null});
    await page.reload();await page.waitForSelector("body.plain");
    await page.locator("#places button").nth(1).tap();
    assert.match(await page.locator("#ask").getAttribute("href"),/\/1$/);
    assert.match(await page.locator("#say").textContent(),/全周を描けません/);
    assert.deepEqual(errors,[]);
    console.log("PASS window",browser.version());
  }finally{await browser.close()}
}
module.exports=test;
if(require.main===module)test(require("playwright"));
