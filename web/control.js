"use strict";
const {core:{invoke},event:{listen,emitTo}}=window.__TAURI__;
const panel=document.getElementById("panel"),message=document.getElementById("message"),mode=document.body.dataset.mode;
const defaults={expandOnAttention:true,soundOnAttention:true,keepFinishedUntilReviewed:true,celebrateMilestones:true,confetti:true,watchMerges:true,askForgeForMerges:true,activityRows:5,taskRows:5,displayName:"",openInDesktopApp:true,automaticUpdates:true,automaticDownload:true,includePrereleases:false};
let prefs={...defaults},version="",profiles=[],displays=[],startup=false,relay={configured:false,active:false,environments:[]},update={status:"unchecked"},busy=false,localConnected=false,notesOpen=false,machineHealth=new Map(),signIn=null,signInTimer=null,advancedRelay=false;
try{Object.assign(prefs,JSON.parse(localStorage.getItem("settings")||"{}"));}catch{}
function el(tag,txt,cls){const e=document.createElement(tag);if(txt!==undefined)e.textContent=String(txt);if(cls)e.className=cls;return e;}
function add(p,...nodes){p.append(...nodes.filter(Boolean));return p;}
function button(label,fn,primary=false){const b=el("button",label,primary?"primary":undefined);b.type="button";b.disabled=busy;b.onclick=fn;return b;}
function report(e){message.textContent=String(e||"");}
function notify(action,value){return emitTo("main","control-action",{action,value});}
async function task(fn){if(busy)return;busy=true;report("");try{await fn();}catch(e){report(e);}finally{busy=false;renderSettings();}}
function setting(title,detail,control){return add(el("div",undefined,"setting"),add(el("div"),el("strong",title),el("small",detail)),control);}
function group(title,...items){return add(el("section",undefined,"group"),el("h2",title),...items);}
function save(key,value){prefs[key]=value;try{localStorage.setItem("settings",JSON.stringify(prefs));}catch{}notify("preferences",{...prefs}).catch(report);renderSettings();}
function toggle(title,detail,key,disabled=false){const i=el("input",undefined,"switch");i.type="checkbox";i.checked=!!prefs[key];i.disabled=disabled;i.setAttribute("aria-label",title);i.onchange=()=>save(key,i.checked);return setting(title,detail,i);}
function stepper(title,detail,key){const n=Number(prefs[key]);const minus=button("-",()=>save(key,Math.max(3,n-1))),plus=button("+",()=>save(key,Math.min(8,n+1)));minus.disabled=n<=3;plus.disabled=n>=8;minus.setAttribute("aria-label","Fewer "+title);plus.setAttribute("aria-label","More "+title);return setting(title,detail,add(el("div",undefined,"stepper"),minus,el("span",n),plus));}
async function refreshMachines(){profiles=await invoke("machines");const data=await invoke("world");localConnected=(data.machines||[]).some(m=>m.id==="local"&&m.shell);machineHealth=new Map((data.machines||[]).map(m=>[m.id,m]));}
function stopSignInTimer(){if(signInTimer!==null){clearTimeout(signInTimer);signInTimer=null;}}
function scheduleSignIn(){stopSignInTimer();if(!signIn?.pending)return;signInTimer=setTimeout(async()=>{try{const result=await invoke("oauth_poll");if(!signIn)return;if(result.pending){signIn=result;scheduleSignIn();}else{signIn=null;relay=result;await refreshMachines();notify("refresh").catch(report);report("");}}catch(e){signIn=null;report(e);}renderSettings();},Math.max(1,signIn.retryAfter||5)*1000);}
async function beginSignIn(){if(busy||signIn)return;await task(async()=>{signIn=await invoke("oauth_begin");scheduleSignIn();try{await invoke("oauth_open");}catch(e){report(e);}});}
async function cancelSignIn(){stopSignInTimer();signIn=null;await task(()=>invoke("oauth_cancel"));}
function renderSettings(){
 if(mode!=="settings")return;
 const oldScroll=window.scrollY;panel.replaceChildren();
 add(panel,add(el("div",undefined,"hero"),el("div","T3","brand"),add(el("div"),el("h1","T3Notch"),el("p","Make the notch yours."))));
 add(panel,group("Attention",toggle("Open on questions","Expand the notch when an agent needs an answer.","expandOnAttention"),toggle("Play a sound","A single notification when a new question or approval arrives.","soundOnAttention"),toggle("Keep finished agents pinned","Keep a Done card until it is reviewed or dismissed.","keepFinishedUntilReviewed")));
 const tasks=button("Tasks",()=>notify("preview","tasks").catch(report)),merge=button("Merge",()=>notify("preview","merge").catch(report));tasks.disabled=merge.disabled=!prefs.celebrateMilestones;
 add(panel,group("Milestones",toggle("Celebrate finished tasks and merges","Show a banner and completion animation.","celebrateMilestones"),toggle("Confetti on merges","Only on landed branches.","confetti",!prefs.celebrateMilestones),setting("Preview","See both animations in the notch.",add(el("div",undefined,"row"),tasks,merge))));
 add(panel,group("Landed branches",toggle("Watch branches for merges","Check branches every 15 seconds.","watchMerges"),toggle("Ask GitHub about pull requests","Also recognize squash merges.","askForgeForMerges",!prefs.watchMerges)));
 const select=el("select");for(const v of ["",...displays]){const o=el("option",v||"Automatic");o.value=v;select.append(o);}select.value=prefs.displayName;select.onchange=()=>save("displayName",select.value);
 add(panel,group("Layout",stepper("Activity rows","Recent commands and file changes shown at once.","activityRows"),stepper("Task rows","Plan steps shown before the +N more indicator.","taskRows"),setting("Display","Choose which screen to use.",select)));
 const s=el("input",undefined,"switch");s.type="checkbox";s.checked=startup;s.onchange=()=>task(async()=>{startup=await invoke("autostart",{enabled:s.checked});});
 add(panel,group("System",setting("Launch at login","Start T3Notch when you log in to Windows.",s),setting("Startup apps","Inspect the Windows startup list.",button("Open Settings",()=>invoke("open_startup_settings").catch(report)))));
 add(panel,group("Opening threads",toggle("Open in the T3 Code app","Bring forward the desktop app if it is running.","openInDesktopApp")));
 const u=update;const summary=({unchecked:"Not checked yet",checking:"Checking...",available:"Version "+u.version+" is available",ready:"Version "+u.version+" is ready to install","up-to-date":"You are up to date",error:u.error})[u.status]||u.status;
 const updateActions=add(el("div",undefined,"row"),button("Check now",()=>task(async()=>{update=await invoke("check_updates",{prerelease:prefs.includePrereleases});})));
 if(u.status==="available")updateActions.append(button("Download",()=>task(async()=>{update={...update,...await invoke("download_update")};}),true));
 if(u.status==="ready")updateActions.append(button("Install and relaunch",()=>{if(confirm("Install the signed update and relaunch?"))invoke("install_update").catch(report);},true));
 if(u.notes)updateActions.append(button(notesOpen?"Hide notes":"What's new",()=>{notesOpen=!notesOpen;renderSettings();}));
 add(panel,group("Updates",setting("T3Notch "+version,summary,updateActions),notesOpen?el("p",u.notes,"notes"):null,toggle("Check automatically","Shortly after launch, then every six hours.","automaticUpdates"),toggle("Download in the background","Installation still waits for you.","automaticDownload",!prefs.automaticUpdates),toggle("Include pre-releases","Also take Windows beta releases.","includePrereleases")));
 const machines=group("Machines",el("p",localConnected?"Local - Connected":"Local - Not connected","status "+(localConnected?"ok":"bad")));
 for(const m of profiles){const enabled=el("input",undefined,"switch");enabled.type="checkbox";enabled.checked=m.enabled;enabled.onchange=()=>task(async()=>{await invoke("machine_change",{id:m.id,enabled:enabled.checked,remove:false});await refreshMachines();notify("refresh").catch(report);});const expiry=m.expiresAt&&m.expiresAt*1000<=Date.now()?" - Pair again":"";
  const remove=button("Remove",()=>{if(confirm("Remove "+m.label+"?"))task(async()=>{await invoke("machine_change",{id:m.id,enabled:null,remove:true});await refreshMachines();notify("refresh").catch(report);});});
  add(machines,add(el("div",undefined,"machine"),setting(m.label+expiry,m.endpoint+" | "+(!m.enabled?"Disabled":machineHealth.get(m.id)?.shell?"Connected":machineHealth.get(m.id)?.error||"Checking connection"),add(el("div",undefined,"row"),enabled,remove))));}
 const link=el("input");link.type="password";link.placeholder="Pairing link or backend URL";link.autocomplete="off";
 const code=el("input");code.type="password";code.placeholder="Pairing code (advanced)";code.autocomplete="off";
 const insecure=el("input");insecure.type="checkbox";const insecureLabel=add(el("label",undefined,"row"),insecure,el("span","Allow unencrypted HTTP for this machine"));
 add(machines,link,code,insecureLabel,add(el("div",undefined,"row"),button("Add machine",()=>task(async()=>{await invoke("pair_machine",{link:link.value,code:code.value||null,insecure:insecure.checked});link.value=code.value="";await refreshMachines();notify("refresh").catch(report);}),true),button("Refresh",()=>task(refreshMachines))));
 add(panel,machines);
 const r=group("T3 Connect");
 if(!relay.configured)r.append(el("p","Public relay configuration is unavailable in this build. Direct machine pairing remains available."));
 else if(signIn?.pending){add(r,el("p","Authorize T3Notch in your browser using the code below."),el("h1",signIn.userCode,"device-code"),el("p",signIn.verificationUri,"muted"),el("p","Waiting for browser approval. Code expires in about "+Math.ceil(signIn.expiresIn/60)+" minute(s).","muted"),add(el("div",undefined,"row"),button("Open browser",()=>invoke("oauth_open").catch(report),true),button("Cancel",cancelSignIn)));}
 else if(!relay.active){add(r,el("p","Sign in using your T3 Connect account to discover linked machines. Your T3 Code credentials are never copied."),button("Sign in with T3 Connect",beginSignIn,true),button(advancedRelay?"Hide advanced":"Advanced token sign-in",()=>{advancedRelay=!advancedRelay;renderSettings();}));if(relay.warning)r.append(el("p",relay.warning,"status bad"));if(advancedRelay){const token=el("input");token.type="password";token.autocomplete="off";token.placeholder="Authorized template token";add(r,token,button("Discover machines",()=>task(async()=>{const value=token.value;token.value="";relay=await invoke("relay_begin",{token:value});})));}}
 else{r.append(el("p",relay.account?"Signed in to T3 Connect":"Temporary authorized session","status ok"));if(relay.account&&!relay.relayAuthorized){add(r,el("p","Machine discovery is authorized. T3 Connect's relay requires a separate authorized t3-relay session token to connect. Direct machine pairing is available above.","status bad"),button(advancedRelay?"Hide advanced":"Advanced relay authorization",()=>{advancedRelay=!advancedRelay;renderSettings();}));if(advancedRelay){const token=el("input");token.type="password";token.autocomplete="off";token.placeholder="Authorized t3-relay session token";add(r,token,button("Authorize relay",()=>task(async()=>{const value=token.value;token.value="";relay=await invoke("relay_begin",{token:value});}),true));}}if(!relay.environments?.length)r.append(el("p","No linked machines found."));for(const env of relay.environments||[]){const linked=profiles.some(m=>m.id==="relay:"+env.environmentId);const connectButton=button(linked?"Reconnect":"Connect",()=>task(async()=>{await invoke("relay_pair",{id:env.environmentId});await refreshMachines();notify("refresh").catch(report);}));connectButton.disabled=busy||!relay.relayAuthorized;add(r,setting(env.label||env.environmentId,linked?"Relay access configured":"Linked environment",connectButton));}add(r,add(el("div",undefined,"row"),button("Refresh machines",()=>task(async()=>{relay=await invoke("relay_refresh");await refreshMachines();})),button(relay.account?"Sign out":"End temporary session",()=>{if(confirm("End T3 Connect authorization? Direct machine connections will remain."))task(async()=>{relay=await invoke("relay_end");await refreshMachines();notify("refresh").catch(report);});})));}
 add(panel,r,add(el("div",undefined,"row"),button("Quick start",async()=>{try{await invoke("open_control",{mode:"walkthrough"});await invoke("close_control");}catch(e){report(e);}}),button("Reset to defaults",()=>{prefs={...defaults};try{localStorage.removeItem("settings");}catch{}notify("preferences",prefs).catch(report);renderSettings();})));
 window.scrollTo(0,oldScroll);
}
let chapter=0,demo={step:-1,switched:false,caption:""},testing=false,testResult=null;
const chapters=[["Welcome to T3Notch","A little window that keeps your coding agents in sight."],["Keep an eye on your agents","Hover over the notch while a pretend agent is working."],["Answer right from the notch","Choose an answer in the notch to continue."],["See work land","The finished plan stays available until you review it."],["Follow multiple agents","Select another card in the notch to change your focus."],["Connect to T3 Code","Run a real connection check against your local T3 Code server."]];
function renderWalkthrough(){
 panel.replaceChildren();add(panel,add(el("div",undefined,"welcome-hero"),el("div","T3","brand"),add(el("div",undefined,"mini-notch"),el("span",chapter===2?"Needs input":"T3Notch"),el("span",chapter===3?"Done":"Preview"))),el("h1",chapters[chapter][0],"chapter"),el("p",chapters[chapter][1]));
 const dots=el("div",undefined,"dots");for(let i=0;i<chapters.length;i++)dots.append(el("i",undefined,i===chapter?"active":""));panel.append(dots);
 const row=el("div",undefined,"row walk-actions");
 if(chapter===0)row.append(button("Get started",async()=>{try{chapter=1;await notify("demo-start");renderWalkthrough();}catch(e){report(e);}},true));
 else if(chapter===1)row.append(button("Next",()=>{chapter=2;renderWalkthrough();},true));
 else if(chapter===2)row.append(button("Continue",()=>{chapter=3;renderWalkthrough();},true));
 else if(chapter===3)row.append(button("Try multiple agents",async()=>{try{await notify("demo-crowd");chapter=4;renderWalkthrough();}catch(e){report(e);}},true));
 else if(chapter===4)row.append(button("Next",()=>{chapter=5;renderWalkthrough();},true));
 else{row.append(button(testing?"Testing...":"Test connection",async()=>{if(testing)return;testing=true;testResult=null;renderWalkthrough();try{const data=await invoke("connect",{token:null});testResult={ok:true,text:"Connected. "+(data.shell?.threads?.length||0)+" thread(s) found."};await notify("demo-tested",true);}catch(e){testResult={ok:false,text:String(e)};}finally{testing=false;renderWalkthrough();}},true));if(testResult)panel.append(el("p",testResult.text,"status "+(testResult.ok?"ok":"bad")));}
 if(chapter===2)row.firstChild.disabled=demo.step<2;
 if(chapter===4)row.firstChild.disabled=!demo.switched;
 if(chapter===5&&testing)row.firstChild.disabled=true;
 add(panel,el("p",demo.caption||"Watch the real notch above the window.","muted"),row);
}
document.getElementById("close").onclick=async()=>{try{if(signIn){stopSignInTimer();await invoke("oauth_cancel");}if(mode==="walkthrough")await notify("demo-end");await invoke("close_control");}catch(e){report(e);}};
if(mode==="settings"){
 renderSettings();
 Promise.allSettled([invoke("app_version").then(v=>version=v),invoke("displays").then(v=>displays=v),invoke("autostart",{enabled:null}).then(v=>startup=v),invoke("relay_status").then(v=>relay=v),refreshMachines()]).then(()=>renderSettings());
 listen("update-state",e=>{update=e.payload;renderSettings();}).catch(report);
 notify("update-state").catch(report);
}else{
 renderWalkthrough();listen("walkthrough-state",e=>{demo=e.payload||demo;if(chapter===1&&demo.step===1)chapter=2;if(chapter===2&&demo.step>=2)chapter=3;renderWalkthrough();}).catch(report);
}
