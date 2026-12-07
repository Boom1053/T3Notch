"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
const root = $("notch"), body = $("expanded"), content = $("content");
const state = { connected:false, descriptor:null, shell:null, detail:null, focused:null, hover:false, force:false, busy:false, promptBusy:false, reviewed:new Set(), seenActive:new Set(), completed:new Set(), error:"", lastRender:"", settings:false };
function el(tag, text, cls) { const e=document.createElement(tag);if(text!==undefined)e.textContent=String(text);if(cls)e.className=cls;return e; }
function append(parent,...children){parent.append(...children.filter(Boolean));return parent;}
function phase(t) {
 if(t.hasPendingApprovals)return "Needs approval";
 if(t.hasPendingUserInput)return "Needs input";
 if(t.session?.status==="error"||t.latestTurn?.state==="error")return "Failed";
 if(t.session?.status==="starting")return "Starting";
 if(t.session?.status==="running"||t.latestTurn?.state==="running")return "Working";
 if(t.latestTurn?.state==="completed"||(t.latestTurn?.state==="interrupted"&&t.latestTurn?.completedAt)||["ready","idle","stopped"].includes(t.session?.status))return "Done";
 return null;
}
function active(){return (state.shell?.threads||[]).filter(t=>!t.archivedAt&&!t.settledAt&&phase(t)&&(phase(t)!=="Done"||(state.completed.has(t.id)&&!state.reviewed.has(t.id))));}
function updateShell(s){
 state.shell=s;
 for(const t of s.threads||[]){const p=phase(t);if(p&&p!=="Done"){state.seenActive.add(t.id);state.completed.delete(t.id);state.reviewed.delete(t.id);}else if(p==="Done"&&state.seenActive.has(t.id)){state.completed.add(t.id);state.seenActive.delete(t.id);}}
 const rows=active();const priority=rows.find(t=>t.hasPendingApprovals||t.hasPendingUserInput);
 if(priority && !rows.some(t=>t.id===state.focused&&(t.hasPendingApprovals||t.hasPendingUserInput)))state.focused=priority.id;
 if(!rows.some(t=>t.id===state.focused))state.focused=rows[0]?.id||null;
 if(state.detail?.id!==state.focused)state.detail=null;
}
function elapsed(t){const a=Date.parse(t?.latestTurn?.startedAt||t?.latestTurn?.requestedAt);if(!Number.isFinite(a))return "";const b=Date.parse(t?.latestTurn?.completedAt);const n=Math.max(0,Math.floor(((Number.isFinite(b)?b:Date.now())-a)/1000));return Math.floor(n/60)+":"+String(n%60).padStart(2,"0");}
function activities(d){return [...(d?.activities||[])].sort((a,b)=>(a.sequence!=null&&b.sequence!=null?a.sequence-b.sequence:0)||Date.parse(a.createdAt)-Date.parse(b.createdAt)||((a.kind.endsWith(".requested")||a.kind.endsWith(".started"))?0:1)-((b.kind.endsWith(".requested")||b.kind.endsWith(".started"))?0:1));}
function prompts(d){const m=new Map();for(const a of activities(d)){const p=a.payload||{},id=p.requestId;if(!id)continue;if(a.kind==="approval.requested"||a.kind==="user-input.requested")m.set(id,{kind:a.kind,id,p});if(a.kind==="approval.resolved"||a.kind==="user-input.resolved")m.delete(id);}return [...m.values()];}
function btn(label,fn,primary=false){const b=el("button",label,"action"+(primary?" primary":""));b.type="button";b.addEventListener("click",fn);return b;}
function line(text,mark,cls=""){return append(el("div",undefined,"line "+cls),el("span",mark,"mark"),el("span",text));}
async function perform(action, extra){if(state.promptBusy)return;state.promptBusy=true;const id=state.focused;try{await invoke("dispatch",{threadId:id,action,...extra});state.error="";await poll(true);}catch(e){state.error=String(e);}finally{state.promptBusy=false;render(true);}}
function promptBox(p){
 const box=el("div",undefined,"box prompt");box.append(el("h3",p.kind==="approval.requested"?"NEEDS APPROVAL":"NEEDS INPUT"));
 if(p.kind==="approval.requested"){
  box.append(el("p",p.p.detail||p.p.requestKind||"Approval requested"));
  const buttons=el("div",undefined,"buttons");for(const [label,decision] of [["Allow","accept"],["Allow for session","acceptForSession"],["Deny","decline"],["Cancel","cancel"]])buttons.append(btn(label,()=>perform("approval",{requestId:p.id,decision}),decision==="accept"));box.append(buttons);
 }else{
  const form=el("form");const fields=[];for(const q of p.p.questions||[]){const group=el("fieldset");group.append(el("legend",q.header||q.question||"Question"),el("p",q.question||""));const opts=[];
   for(const o of q.options||[]){const input=el("input");input.type=q.multiSelect?"checkbox":"radio";input.name=q.id;input.value=o.label;opts.push(input);group.append(append(el("label"),input,el("span",o.label+(o.description?" Â· "+o.description:""))));}
   if(!opts.length){const input=el("input");input.type="text";opts.push(input);group.append(input);}fields.push([q,opts]);form.append(group);
  }
  const submit=btn("Submit",()=>{const answers={};for(const [q,opts] of fields){const v=opts.filter(i=>i.type==="text"||i.checked).map(i=>i.value).filter(Boolean);if(!v.length)return;answers[q.id]=q.multiSelect?v:v[0];}perform("input",{requestId:p.id,answers});},true);form.append(submit);box.append(form);
 }return box;
}
function render(force=false){
 const rows=active(),t=rows.find(x=>x.id===state.focused),attention=rows.some(x=>x.hasPendingApprovals||x.hasPendingUserInput),expanded=state.hover||state.force||attention||!state.connected||state.settings;
 root.classList.toggle("attention",attention);body.hidden=!expanded;
 $("status").textContent=!state.connected?"Setup":phase(t||{})||"Idle";
 $("logo").classList.toggle("pulse",["Working","Starting"].includes(phase(t||{})));
 $("clock").textContent=elapsed(t);$("count").textContent=rows.length>1?rows.length:"";
 const width=expanded?Math.max(470,Math.min(rows.length,3)*152+(Math.min(rows.length,3)-1)*7+32)+28:436;
 const key=JSON.stringify([state.connected,expanded,state.settings,rows,t,state.detail,state.error,state.promptBusy]);
 if(force||key!==state.lastRender){state.lastRender=key;
  if(!state.connected){if(!content.querySelector("#token")){content.replaceChildren();const token=el("input");token.id="token";token.type="password";token.placeholder="Bearer token (optional)";append(content,el("h2","Connect to T3 Code"),el("p","Start T3 Code on this machine, then connect." ,"subtle"),token,btn("Connect",()=>connect(token.value),true));}}
  else if(expanded){content.replaceChildren();if(rows.length>1){
   const groups=new Map();for(const r of rows){const name=state.shell.projects?.find(p=>p.id===r.projectId)?.title||"Project";if(!groups.has(name))groups.set(name,[]);groups.get(name).push(r);}
   for(const [name,items] of groups){const deck=el("div",undefined,"deck");for(const r of items){const card=el("button",undefined,"card"+(r.id===state.focused?" active":"")+(r.hasPendingApprovals||r.hasPendingUserInput?" needs":""));append(card,el("small",r.modelSelection?.model||"Agent"),el("strong",r.title),el("span",phase(r)+(phase(r)==="Done"?" Â· Dismiss":""),"phase"));card.onclick=()=>{if(phase(r)==="Done"){state.reviewed.add(r.id);updateShell(state.shell);}else{state.focused=r.id;state.detail=null;}render(true);poll(true);};deck.append(card);}append(content,el("h3",name.toUpperCase()),deck);}
  }
  if(t){append(content,el("h2",t.title),append(el("div",undefined,"row spread"),el("span",t.modelSelection?.model||"Agent","subtle"),el("span",t.branch||"","subtle")),el("div",(state.descriptor?.label||"Local")+" Â· Windows","subtle"));
   const all=activities(state.detail),tools=all.filter(a=>a.kind.startsWith("tool.")||a.kind.includes("file")).slice(-5).reverse();
   if(tools.length){content.append(el("h3","ACTIVITY"));for(const a of tools)content.append(line(a.summary,a.kind.endsWith(".completed")?"âœ“":"â€¢",a.kind.endsWith(".completed")?"done":""));}
   const plan=all.filter(a=>a.kind==="turn.plan.updated"&&(!t.latestTurn?.turnId||a.turnId===t.latestTurn.turnId)).at(-1)?.payload?.plan||[];
   if(plan.length){content.append(el("h3","TASKS"));for(const p of plan.slice(0,8))content.append(line(p.step,p.status==="completed"?"âœ“":p.status==="inProgress"?"â—‰":"â—‹",p.status==="completed"?"done":p.status));}
   const pending=prompts(state.detail);if(pending.length)content.append(promptBox(pending[0]));
   const actions=el("div",undefined,"buttons");if(phase(t)==="Done")actions.append(btn("Dismiss",()=>{state.reviewed.add(t.id);updateShell(state.shell);render(true);}));else actions.append(btn("Interrupt",()=>{if(confirm("Interrupt this turn?"))perform("interrupt",{turnId:t.latestTurn?.turnId});}));content.append(actions);
  }else content.append(el("p","No agents running yet.","subtle"));
  } else content.replaceChildren();
  $("error").textContent=state.error;
 }
 root.style.width=width+"px"; layout(width,expanded);
}
let lastSize="";
function layout(w,expanded){const h=expanded?Math.min(860,32+body.scrollHeight):32;const key=w+":"+h;if(key===lastSize)return;lastSize=key;const r=expanded?26:14;const top=14;$("shape").setAttribute("viewBox","0 0 "+w+" "+h);const b=Math.min(r,h-top);$("silhouette").setAttribute("d",`M0 0 Q${top} 0 ${top} ${top} V${h-b} Q${top} ${h} ${top+b} ${h} H${w-top-b} Q${w-top} ${h} ${w-top} ${h-b} V${top} Q${w-top} 0 ${w} 0 Z`);invoke("fit",{width:w,height:h}).catch(e=>console.error(e));}
async function connect(token){if(state.busy)return;state.busy=true;try{const data=await invoke("connect",{token:token||null});state.connected=true;state.descriptor=data.descriptor;state.error="";updateShell(data.shell);}catch(e){state.error=String(e);}finally{state.busy=false;render(true);}if(state.connected)poll(true);}
async function poll(force=false){if(state.busy||!state.connected)return;state.busy=true;try{updateShell(await invoke("shell"));const id=state.focused;if(id){const d=await invoke("detail",{threadId:id});if(state.focused===id)state.detail=d.thread;}state.error="";}catch(e){state.error=String(e);if(state.error.includes("401")||state.error.includes("403"))state.connected=false;}finally{state.busy=false;render(force);}}
root.addEventListener("mouseenter",()=>{state.hover=true;render();});root.addEventListener("mouseleave",()=>{state.hover=false;render();});$("strip").addEventListener("click",()=>{state.force=!state.force;render();});
async function loop(){await poll();setTimeout(loop,active().length?800:3000);}render(true);connect();loop();setInterval(()=>{$("clock").textContent=elapsed(active().find(t=>t.id===state.focused));},1000);
