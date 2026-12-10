import { chooseSession, pick } from './sessionBrowser.mjs';
import {chromium} from 'playwright';
import {readFileSync,writeFileSync,existsSync} from 'node:fs';
import assert from 'node:assert/strict';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.EXEC_TEST_URL,token=readFileSync(process.env.EXEC_TEST_TOKEN,'utf8').trim(),work=process.env.EXEC_TEST_WORKSPACE,evidence=process.env.EXEC_TEST_EVIDENCE;
async function api(path,method='GET',body) {
  const r=await fetch(url+path,{method,headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0",'Content-Type':'application/json'},body:body===undefined?undefined:JSON.stringify(body)});
  const value=await r.json();assert(r.ok,JSON.stringify(value));return value;
}
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})});
const reports=[];
try {
  for(const language of ['en','zh-Hans','la']) {
    const context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:900}}),page=await context.newPage();
    const errors=[],external=[],decisions=[];
    page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>{if(r.method()==='POST'&&r.url().includes('/approvals/'))decisions.push(r.postDataJSON());});
    await context.route('**/*',route=>{const target=new URL(route.request().url());if(['http:','https:'].includes(target.protocol)&&target.origin!==url){external.push(target.origin);return route.abort();}return route.continue();});
    const session=await api(apiRoute('createSession').path,'POST',{recipe:{id:'tools',revision:1},workspaceId:'work'});
    await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();
    await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,session.id);await page.locator('#message').waitFor();
    for(const action of ['approve','nonzero','deny']) {
      const path=`browser-${language}-${action}.txt`;
      await page.locator('#message').fill(JSON.stringify({action,path}));await page.locator('form.composer button.primary').click();
      const approval=page.locator('.approval');await approval.waitFor({timeout:20000});await approval.locator('.command-preview').waitFor();
      const pending=(await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path)).approvals.find(a=>a.status==='pending');assert.equal(pending.preview.kind,'command');
      const text=await approval.textContent();assert(text.includes(pending.preview.digest)&&text.includes('bubblewrap')&&text.includes('/usr/bin/bash'));
      assert(!existsSync(work+'/'+path),'Command ran before approval');
      const label={'en':'Command preview','zh-Hans':'命令预览','la':'Praevisio mandati'}[language];assert(text.includes(label));
      if(action==='approve') {
        for(const body of [{decision:'approve'},{decision:'approve',previewDigest:'0'.repeat(64)}]) {
          const r=await fetch(url+apiRoute('decideApproval',{approvalId:pending.id}).path,{method:'POST',headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0",'Content-Type':'application/json'},body:JSON.stringify(body)});
          assert(!r.ok);assert.equal((await r.json()).error.code,'approval.previewMismatch');
        }
        assert(!existsSync(work+'/'+path));await page.screenshot({path:evidence+`/command-preview-${language}.png`,fullPage:true});
      }
      await approval.locator('button').nth(action==='deny'?1:0).click();await approval.waitFor({state:'detached'});
      for(let n=0;n<100;n++){if((await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path)).runs.at(-1)?.state==='completed')break;await new Promise(r=>setTimeout(r,50));}
      const after=await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path);assert.equal(after.runs.at(-1).state,'completed');assert.equal(decisions.at(-1).previewDigest,pending.preview.digest);
      if(action==='deny')assert(!existsSync(work+'/'+path));else {
        assert.equal(readFileSync(work+'/'+path,'utf8'),'Armillary 星月 ē');
        const result=after.messages.flatMap(m=>m.blocks).filter(b=>b.toolResult?.name==='Exec').at(-1).toolResult;
        assert.equal(result.receipt.command.exitCode,action==='nonzero'?7:0);assert.equal(result.isError,action==='nonzero');
        await page.locator('.tool-event[data-receipt="command"]').last().click();await page.locator('.command-receipt').first().waitFor();await page.locator('.session-inspector[open] .inspector-head button').click();
      }
    }
    await page.reload();await chooseSession(page,session.id);await page.locator('.tool-event[data-receipt="command"]').last().click();await page.locator('.command-receipt').first().waitFor();await page.locator('.session-inspector[open] .inspector-head button').click();
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1));assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
    await page.screenshot({path:evidence+`/command-receipt-${language}.png`,fullPage:true});
    reports.push({language,passed:true,approveNonzeroDeny:true,digestBound:true,missingOrWrongDigestRejected:true,receiptSurvivesReload:true,offlineResources:true});await context.close();
  }
} finally {await browser.close();}
writeFileSync(evidence+'/command-browser-acceptance.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports,null,2));
