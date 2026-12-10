import assert from 'node:assert/strict';
import {build,preview} from 'vite';
import {mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {chromium} from '@playwright/test';
import {pick} from './sessionBrowser.mjs';
const directory=await mkdtemp(join(tmpdir(),'armillary-research-browser-'));
let browser,server;
try{
  await build({configFile:'web/vite.config.ts',build:{outDir:directory,rollupOptions:{input:resolve('web/test/browser/research.html')}},logLevel:'error'});
  server=await preview({configFile:'web/vite.config.ts',build:{outDir:directory},preview:{host:'127.0.0.1',port:0},logLevel:'error'});
  const {port}=server.httpServer.address(),origin=`http://127.0.0.1:${port}`;
  browser=await chromium.launch({...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{}),headless:true,args:['--no-proxy-server']});
  const page=await browser.newPage(),external=[],errors=[];page.on('requestfailed',r=>console.error('Browser request failed:',r.url(),r.failure()?.errorText));page.on('pageerror',e=>errors.push(e.message));
  await page.route('**/*',route=>{if(new URL(route.request().url()).origin!==origin){external.push(route.request().url());return route.abort();}return route.continue();});
  await page.goto(`${origin}/test/browser/research.html`,{waitUntil:'domcontentloaded',timeout:60000});await page.getByRole('button',{name:'查看已存证据'}).click();
  await page.getByText('这里显示抓取时保存的内容', {exact:false}).waitFor({timeout:15000}).catch(async error=>{throw Error(`Evidence did not open: ${await page.locator('#error').textContent()}`,{cause:error});});
  assert.ok(await page.locator('pre').filter({hasText:'window.injected'}).count());assert.equal(await page.evaluate(()=>window.injected),undefined);assert.equal(await page.locator('.research-evidence img,.research-evidence script').count(),0);
  await page.getByRole('button',{name:'将已确认网页显式收录到所选记忆档案库'}).click();
  await pick(page,page.getByRole('combobox'),{label:'pages@1'});await page.getByRole('button',{name:'将已确认网页显式收录到所选记忆档案库'}).click();
  await page.getByText('收录回执尚未确认', {exact:false}).waitFor();
  await page.reload();await page.getByRole('button',{name:'查看已存证据'}).click();await page.getByText('收录回执尚未确认', {exact:false}).waitFor();
  await page.getByRole('button',{name:'重试原提交'}).click();await page.getByText('已收录到原文记忆库',{exact:false}).waitFor();
  const requests=await page.evaluate(()=>JSON.parse(sessionStorage.getItem('test.requests')));assert.equal(requests.length,2);assert.deepEqual(requests[0],requests[1]);assert.deepEqual(external,[]);assert.deepEqual(errors,[]);
  console.log('Browser: stored text is inert, external resources are never loaded, collection survives reload and reuses the exact request.');
}finally{await browser?.close();if(server)await new Promise(resolve=>server.httpServer.close(resolve));await rm(directory,{recursive:true,force:true});}
