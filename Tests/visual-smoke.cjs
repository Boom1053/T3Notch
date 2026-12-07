// Isolated visual geometry check. No live T3 Code requests or user browser profile.
"use strict";
const assert=require("node:assert/strict");
const fs=require("node:fs"),os=require("node:os"),path=require("node:path");
const {spawn}=require("node:child_process");
const {pathToFileURL}=require("node:url");
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const edge=process.env.T3NOTCH_TEST_BROWSER||path.join(process.env["ProgramFiles(x86)"]||"C:/Program Files (x86)","Microsoft/Edge/Application/msedge.exe");
const profile=fs.mkdtempSync(path.join(os.tmpdir(),"notch-visual-"));
const browser=spawn(edge,["--headless=new","--disable-gpu","--disable-background-networking","--no-first-run","--no-default-browser-check","--remote-debugging-port=0","--remote-debugging-address=127.0.0.1","--user-data-dir="+profile,"about:blank"],{stdio:"ignore",windowsHide:true});
let socket;
async function main(){
 let port;
 for(let i=0;i<100;i++){try{port=Number(fs.readFileSync(path.join(profile,"DevToolsActivePort"),"utf8").split(/\r?\n/)[0]);if(port)break;}catch{}await sleep(50);}
 assert.ok(port,"Headless browser failed to start");
 const targets=await fetch("http://127.0.0.1:"+port+"/json/list").then(r=>r.json());
 socket=new WebSocket(targets.find(t=>t.type==="page").webSocketDebuggerUrl);
 await new Promise((resolve,reject)=>{socket.addEventListener("open",resolve,{once:true});socket.addEventListener("error",reject,{once:true});});
 let id=0;const pending=new Map(),errors=[];
 socket.addEventListener("message",e=>{const m=JSON.parse(e.data);if(m.id&&pending.has(m.id)){const cb=pending.get(m.id);pending.delete(m.id);m.error?cb.reject(Error(m.error.message)):cb.resolve(m.result);}if(m.method==="Runtime.exceptionThrown")errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);});
 function cdp(method,params={}){return new Promise((resolve,reject)=>{const n=++id;pending.set(n,{resolve,reject});socket.send(JSON.stringify({id:n,method,params}));});}
 async function evaluate(expression){const r=await cdp("Runtime.evaluate",{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||r.exceptionDetails.text);return r.result.value;}
 await cdp("Runtime.enable");await cdp("Page.enable");
 await cdp("Emulation.setDeviceMetricsOverride",{width:540,height:860,deviceScaleFactor:1,mobile:false});
 await cdp("Page.addScriptToEvaluateOnNewDocument",{source:`window.__TAURI__={core:{invoke:async(name)=>{if(name==="connect")return {descriptor:{environmentId:"fixture",label:"Local"},shell:{threads:[],projects:[]}};if(name==="world")return {machines:[]};if(name==="cursor_near")return false;if(name==="machines"||name==="displays")return [];return {}; }},event:{listen:async()=>{},emitTo:async()=>{}}};`});
 await cdp("Page.navigate",{url:pathToFileURL(path.resolve("web/index.html")).href});
 for(let i=0;i<50;i++){if(await evaluate('typeof demoFrame==="function"'))break;await sleep(50);}
 // The fixture disables all live polling by entering a simulated demo.
 await evaluate('state.busy=false;startDemo();state.demo.step=1;demoFrame();true');await sleep(750);
 const question=await evaluate(`(()=>({question:document.querySelector(".prompt>p")?.textContent,choiceCount:document.querySelectorAll(".question-option").length,taskIcons:document.querySelectorAll(".task-row .glyph").length,activityIcons:document.querySelectorAll(".activity-icon .glyph").length,disabled:document.querySelector(".prompt>.action")?.disabled,geometry:[root.clientWidth,root.clientHeight]}))()`);
 assert.equal(question.question,"How should the demo continue?");assert.equal(question.choiceCount,2);assert.equal(question.taskIcons,3);assert.equal(question.activityIcons,1);assert.equal(question.disabled,true);assert.equal(question.geometry[0],498);
 await evaluate('document.querySelector(".question-option input").click();true');assert.equal(await evaluate('document.querySelector(".prompt>.action").disabled'),false);
 await evaluate('document.querySelector(".prompt>.action").click();true');await sleep(750);
 assert.equal(await evaluate('state.demo.step'),2);
 await evaluate('state.demo.step=3;demoFrame();state.shell.threads.forEach(t=>t.projectId="demo:project");render(true);true');await sleep(750);
 const deck=await evaluate(`(()=>({width:root.clientWidth,cards:[...document.querySelectorAll(".card")].map(c=>[c.offsetWidth,c.offsetHeight]),overflow:document.querySelector(".deck").scrollWidth>document.querySelector(".deck").clientWidth,model:document.querySelector(".provider-claude")?getComputedStyle(document.querySelector(".provider-claude")).color:null}))()`);
 assert.equal(deck.width,530);assert.deepEqual(deck.cards,[[152,84],[152,84],[152,84]]);assert.equal(deck.overflow,false);assert.equal(deck.model,"rgb(217, 119, 87)");
 await evaluate('celebrate("Branch merged","feature/demo → main");render(true);true');await sleep(120);
 assert.equal(await evaluate('document.querySelectorAll(".confetti i").length'),18);
 assert.equal(await evaluate('document.querySelector(".milestone").classList.contains("merged")'),true);
 await evaluate('state.milestone=null;state.force=false;state.hover=false;render(true);true');await sleep(750);
 const collapsed=await evaluate('({width:root.clientWidth,height:root.clientHeight,hidden:body.hidden})');
 assert.deepEqual(collapsed,{width:436,height:32,hidden:true});
 assert.equal(errors.length,0,errors.join("\n"));
 console.log("VISUAL_SMOKE_OK",JSON.stringify({question,deck,confetti:18}));
}
main().catch(e=>{console.error(e);process.exitCode=1;}).finally(async()=>{if(socket)socket.close();browser.kill();await sleep(300);try{fs.rmSync(profile,{recursive:true,force:true});}catch{}});
