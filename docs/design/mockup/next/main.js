// Puts the screens together and moves everything that moves.
const sky=new Scene($('#sky'));sky.a=sky.b='dunes';sky.ha=sky.hb='evening';sky.push=0;S.weather='';S.status='в пути';
const accent=h=>{const a=HOURS[h].ac;document.documentElement.style.setProperty('--ac',$('.app').classList.contains('lt')&&S.view!=='stories'?{morning:'#b3502c',day:'#1c66ad',evening:'#b14a12',night:'#3a57b8'}[h]:a);document.documentElement.style.setProperty('--on',$('.app').classList.contains('lt')&&S.view!=='stories'?'#fff':'#1a1322')};
const VIEWS={chat:chatView,stories:storiesView,options:optionsView};
function nav(){
 const n=$('#nav');if(S.view==='options'){n.innerHTML=`<button class="ch" data-go="chat">${ic('left',19,2.2)}Назад к друзьям</button>${TABS.map(([g,all])=>`<h4>${g}</h4>${all.map(([k,t,i])=>`<button class="ch ${k===S.tab?'on':''}" data-tab="${k}">${ic(i,19,2)}${t}</button>`).join('')}`).join('')}<div class="gap"></div>`;return}
 const row=(c,i,l)=>`<div class="ch ${l==='chs'&&S.view==='chat'&&i===S.ch?'on':''}" style="--c:${c.c}" role="button" tabindex="0" data-l="${l}" data-i="${i}">${ic(c.i,19,2.1)}${esc(c.n)}${c.b?`<b>${c.b}</b>`:''}<button class="edit" aria-label="Изменить «${esc(c.n)}»">${ic('pen',15,2)}</button></div>`;
 n.innerHTML=(S.stories?`<button class="ch story ${S.view==='stories'?'on':''}" data-go="stories" style="--c:#ffe06b"><span class="pile">${[['sea','day',3],['forest','evening',6],['peaks','morning',2]].map(a=>`<img alt="" src="${shot(...a)}">`).join('')}</span><span>Истории<small>31 новый снимок</small></span></button>`:'')+S.chs.map((c,i)=>row(c,i,'chs')).join('')+`<button class="ch" data-new="text">${ic('plus',19,2.1)}Новый канал</button><h4>Комнаты<button class="ib" data-new="voice" aria-label="Новая комната" style="width:28px;height:28px">${ic('plus',17,2.1)}</button></h4>`+S.rooms.map((c,i)=>row(c,i,'rooms')).join('')+`<div class="gap"></div><div class="me"><span class="pic"></span><div>${esc(NAME[ME])}<small>${esc(S.status)}</small></div><button class="ib" data-go="options" aria-label="Настройки">${ic('gear',20,1.7)}</button></div>`;
 $('.me .pic',n).replaceWith(face(ME,38,PPL[ME].f,()=>PPL[ME].c))}
$('#nav').onclick=e=>{const b=e.target.closest('.edit'),r=e.target.closest('[data-l]');if(b){const l=S[r.dataset.l];return channelDialog(r.dataset.l==='rooms'?'voice':'text',{list:l,i:+r.dataset.i})}
 const g=e.target.closest('[data-go]'),t=e.target.closest('[data-tab]'),n=e.target.closest('[data-new]');if(g)show(g.dataset.go);else if(t){S.tab=t.dataset.tab;show('options')}else if(n)channelDialog(n.dataset.new);else if(r){if(r.dataset.l==='chs'){S.ch=+r.dataset.i;S.chs[S.ch].b=0;show('chat')}else toast('Голосовые комнаты остаются как сейчас')}};
$('#nav').onkeydown=e=>{if(e.key==='Enter'&&e.target.matches('[data-l]'))e.target.click()};
function show(v){hush();S.leave?.();S.leave=null;S.view=v;for(const s of live)if(!s.c.isConnected||$('#stage').contains(s.c))live.delete(s);const st=$('#stage');st.replaceChildren(VIEWS[v]());if(v!=='stories'){sky.go(v==='chat'?S.chs[S.ch].p:sky.b);sky.hour(S.hour);S.weather='';accent(S.hour)}nav();marks()}
const GO=[['chat','Чат'],['stories','Истории'],['event','Событие'],['create','Новый канал'],['special','Особенное'],['options','Настройки'],['roles','Роли']];
$('#guide').innerHTML=GO.map(([k,n])=>`<button data-k="${k}">${n}</button>`).join('');
const marks=k=>{k??=S.view==='options'&&S.tab==='roles'?'roles':S.view;$$('#guide button').forEach(b=>b.classList.toggle('on',b.dataset.k===k))};
function jump(k){if(over.classList.contains('on'))shutOver();if(k==='event'){show('stories');openEvent(2);marks('event')}else if(k==='create'){show('chat');channelDialog('text')}else if(k==='special'){show('chat');S.stories=false;nav();channelDialog('special')}else if(k==='roles'){S.tab='roles';show('options')}else{if(k==='options')S.tab='me';show(VIEWS[k]?k:'chat')}if(k!=='special'&&!S.stories){S.stories=true;nav()}}
$('#guide').onclick=e=>{const b=e.target.closest('button');if(b)jump(b.dataset.k)};
$('#logo').innerHTML=badge('tiny',PAL.tiny,28);

const crowd=Object.values(PPL).slice(0,6).map((p,k)=>({dx:0,dt:0,step:k*1.7,rug:p.c[0]}));let before=performance.now(),T=0;
function tick(at){requestAnimationFrame(tick);const dt=Math.min(.05,(at-before)/1000);before=at;if(dt<=0||document.hidden)return;T+=dt;
 for(const f of loops)if(f(dt)===false)loops.delete(f);if(still){sky.t=sky.ht=1}
 sky.push*=Math.pow(.02,dt);const road=S.view==='stories',phone=innerWidth<801,go=still?0:1;for(const p of crowd){p.dt=dt*go*(1+sky.push);p.size=road?1.5:1}
 sky.speed=still?0:.6+sky.push;sky.frame(still?.0001:dt,T,phone&&!road?null:crowd,S.weather,road?{left:phone?20:innerWidth*.36,width:Math.min(300,innerWidth*.6)}:{left:16,width:206});
 for(const s of live){if(!s.c.isConnected){live.delete(s);continue}if(still){s.t=s.ht=1}s.speed=still?0:.5;s.frame(still?.0001:dt,T,null,s.fall_);s.after?.(s.x,s.W,s.H,T,dt)}drawFaces(still?3:T)}
jump(location.hash.slice(1)||'chat');addEventListener('hashchange',()=>jump(location.hash.slice(1)));requestAnimationFrame(tick);
