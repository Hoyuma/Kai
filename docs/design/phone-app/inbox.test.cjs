// 本人による確定の手前まで。合成 API で試験し、確認後の POST は許可しない。
const assert=require('node:assert/strict');
const path=require('node:path');
const {createHash}=require('node:crypto');

async function test({chromium}){
  const {page}=await import('../../../cloud/page.mjs');
  const browser=await chromium.launch({channel:'msedge',args:['--disable-gpu']});
  try{
    const p=await browser.newPage({viewport:{width:402,height:874},isMobile:true,
      hasTouch:true,serviceWorkers:'block',reducedMotion:'reduce'});
    p.setDefaultTimeout(7000);
    const errors=[],calls=[],origin='https://kai.test';
    p.on('pageerror',e=>errors.push(e.message));
    const fake=text=>createHash('sha256').update(text).digest('hex');
    const device_id='dev_'+fake('phone').slice(0,32);
    const project='見本',world='冬の峠',generation=7,places=['稜線','岩場','谷から'],scope=fake('scope');
    const ticket=JSON.stringify(['kai.window.1',origin,device_id,project,world,generation,places,scope]);
    await p.route('**/*',r=>{
      const q=r.request(),u=new URL(q.url());
      calls.push(q.method()+' '+u.pathname);
      if(u.origin!==origin)return r.abort();
      if(q.method()==='GET'){
        if(u.pathname==='/')return r.fulfill({contentType:'text/html; charset=utf-8',body:page('app')});
        if(u.pathname==='/api/shelf')return r.fulfill({json:{shelf:true,items:[],reviews:[],asks:[],pc:'closed'}});
        if(u.pathname==='/api/device')return r.fulfill({json:{name:'見本',created:1797800000000,until:1813000000000}});
        if(u.pathname==='/api/windows')return r.fulfill({json:{device_id,windows:[]}});
      }
      if(q.method()==='POST'&&u.pathname==='/api/windows/preview'&&q.postDataJSON()?.ticket===ticket)
        return r.fulfill({json:{target:fake(ticket),device_id,project,world,generation,places,scope}});
      return r.abort();
    });
    await p.goto(origin);
    await p.getByRole('button',{name:'設定'}).click();
    await p.getByRole('button',{name:/窓の受信箱/}).click();
    await p.getByRole('button',{name:'依頼文を貼る'}).click();
    await p.getByRole('textbox',{name:'依頼文'}).fill(ticket);
    await p.getByRole('button',{name:'内容を確認する'}).click();
    await p.getByRole('button',{name:'この端末だけに 1 回頼む'}).waitFor();
    const card=p.getByRole('dialog');
    for(const x of [project,world,'7',...places,fake(ticket),device_id,origin,'10 分','24 時間'])
      assert.ok((await card.textContent()).includes(x),x);
    assert.ok(await card.evaluate(e=>e.scrollWidth===e.clientWidth));
    if(process.argv.includes('--shots'))await p.screenshot({path:path.join(__dirname,'../screens/phone-inbox.png')});
    await p.setViewportSize({width:874,height:402});
    assert.ok(await card.evaluate(e=>e.scrollWidth===e.clientWidth));
    await p.getByRole('button',{name:'頼まずに戻る'}).click();
    await p.getByRole('button',{name:'依頼文を貼る'}).waitFor();
    assert.deepEqual(calls.filter(c=>!c.startsWith('GET ')),['POST /api/windows/preview']);
    assert.deepEqual(errors,[]);
  }finally{await browser.close()}
}
module.exports=test;
if(require.main===module)test(require('playwright'));
