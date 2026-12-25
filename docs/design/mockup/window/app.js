const $=(q,r=document)=>r.querySelector(q),$$=(q,r=document)=>[...r.querySelectorAll(q)];
const el=(h)=>{const t=document.createElement('template');t.innerHTML=h.trim();return t.content.firstElementChild};
const logo=(k,s)=>badge(k==='face'&&s<32?'tiny':k,PAL[k],s),LOGOS=Object.fromEntries(Object.entries(L).filter(([k])=>k!=='tiny'));
const ME='vasya';
const PPL={anya:{c:['#ff7aa8','#ffb36b'],f:'fire',e:'salute'},borya:{c:['#6f9bff','#8fe0ff'],f:'pixels',e:'bolt'},vasya:{c:['#ff9a4c','#ffd36b'],f:'caravan',e:'camel'},gena:{c:['#46c7b2','#b5efc9'],f:'orbit',e:'sparks'},dasha:{c:['#b79cff','#ff9ad5'],f:'aurora',e:'sparks'},erjan:{c:['#3fcf9f','#ffe06b'],f:'none',e:'camel'},mira:{c:['#ff9fb8','#ffe3a0'],f:'petals',e:'blizzard'},lyosha:{c:['#5fd6ea','#a7b8ff'],f:'snow',e:'blizzard'}};
const CH=[
 {n:'Общий',t:'обо всём сразу',p:'dunes',w:'clear'},{n:'Игры',t:'кто во что и когда',p:'peaks',w:'snow'},{n:'Кино',t:'пятничные просмотры',p:'forest',w:'fireflies'},{n:'Музыка',t:'что сейчас играет',p:'sea',w:'clear'},{n:'Поездка',t:'едем в июле',p:'steppe',w:'petals'}];
const TALK=[
 [['mira','18:40','Нашла у родителей коробку со старыми фотками. Мы там такие смешные'],['erjan','18:44','Сканируй всё, даже то, где я с усами',{rx:[['😂',6,1]]}],['dasha','19:02','Кто вечером заходит? Я до одиннадцати свободна'],['borya','19:03','Я буду, только поем'],['anya','19:05','Смотрите, что у меня за окном',{shot:['sea','evening'],rx:[['🔥',4,1],['😍',2,0]]}],['erjan','19:06','Это ты где вообще?'],['vasya','19:08','Захожу в голос через пять минут',{rx:[['👍',3,0]]}]],
 [['lyosha','17:58','Вчера в конце у меня отвалился звук, а вы так и не заметили'],['vasya','18:03','Заметили. Было хорошо',{rx:[['😂',4,0]]}],['borya','18:20','Поставил новую карту, весит всего ничего'],['lyosha','18:24','Скинь сюда, у меня с сайта не качается'],['borya','18:26','',{file:['карта_ущелье.zip','412 МБ']}],['vasya','18:31','Качаю. Собираемся в восемь?'],['lyosha','18:32','В восемь. Кто опоздает, тот играет за медика',{rx:[['😂',5,1]]}]],
 [['mira','вчера','Голосуем за пятницу: старая фантастика или детектив'],['gena','вчера','Детектив, фантастика была два раза подряд',{rx:[['🕵️',3,0]]}],['dasha','вчера','Я за детектив, но с чаем и печеньем'],['mira','вчера','Тогда решено. Показываю экран в девять',{shot:['forest','night'],rx:[['🍿',6,1]]}]],
 [['gena','16:11','Нашёл запись, где волны и больше ничего. Под неё отлично работается'],['anya','16:15','Положи в комнату, вместе послушаем'],['gena','16:16','',{file:['волны_три_часа.flac','388 МБ']}],['erjan','16:40','Под это я уснул прямо за столом',{rx:[['😴',4,1]]}]],
 [['borya','11:47','Машина готова, резина новая, музыка с меня'],['mira','12:02','Юрты свободны с десятого по четырнадцатое'],['lyosha','12:09','Берём две, нас же восемь',{rx:[['🏕️',7,1]]}],['mira','12:10','Вот так там утром',{shot:['steppe','morning'],rx:[['😍',5,0]]}],['borya','12:30','Я за рулём туда, обратно кто-нибудь другой'],['vasya','12:31','Обратно я']]];
const CHAT=[['dasha','А я говорила, что караван дойдёт быстрее'],['borya','Всё, поел. Где все?'],['mira','Сделайте кто-нибудь погромче Гену'],['erjan','Я тут, просто молчу'],['anya','Кто поменял погоду? Мне нравится']];
const ENTER={sparks:'Искры',salute:'Салют',bolt:'Молния',blizzard:'Метель',camel:'Верхом'};
const WEATHER={own:'Как у места',clear:'Ясно',snow:'Снег',rain:'Дождь',fireflies:'Светлячки',petals:'Лепестки',embers:'Искры'};
const DEF={logo:'face',ch:0,place:'own',hour:'clock',weather:'own',sheet:'dark',ac:null,glass:100,r:14,fs:15,dens:'roomy',frame:'caravan',c1:'#ff9a4c',c2:'#ffd36b',shine:true,enter:'camel',status:'в пути',motion:matchMedia('(prefers-reduced-motion:reduce)').matches?'still':'all',tab:'win',set:true,muted:false,deaf:false,joined:true};
let S={...DEF};try{S={...DEF,...JSON.parse(localStorage.getItem('aravan-look')||'{}')}}catch{}
for(const[k,v]of new URLSearchParams(location.hash.slice(1)))S[k]=v==='true'?true:v==='false'?false:/^\d+$/.test(v)?+v:v;
const save=()=>{try{localStorage.setItem('aravan-look',JSON.stringify(S))}catch{}};
const colsOf=k=>k===ME?[S.c1,S.c2]:PPL[k].c,frameOf=k=>k===ME?S.frame:PPL[k].f,enterOf=k=>k===ME?S.enter:PPL[k].e;
const online=['vasya','dasha','borya','anya','mira','erjan'],away={gena:'спит',lyosha:'был час назад'},seen={dasha:'в голосе',borya:'в голосе',anya:'слушает музыку',mira:'в голосе',erjan:'на связи'};
let room=['dasha','borya','mira'];if(S.joined)room.push(ME);

// Springs. Everything that moves in answer to a person goes through here.
const springs=new Set();
function spring(from,to,f,{k=260,c=22,then}={}){if(S.motion==='still'){f(to);then?.();return{stop(){}}}const s={x:from,v:0,to,f,k,c,then,stop(){springs.delete(s)}};f(from);springs.add(s);return s}
function stepSprings(dt){for(const s of springs){for(let i=0;i<3;i++){const h=dt/3;s.v+=((s.to-s.x)*s.k-s.v*s.c)*h;s.x+=s.v*h}if(Math.abs(s.v)<.02*Math.max(1,Math.abs(s.to))&&Math.abs(s.to-s.x)<.004*Math.max(1,Math.abs(s.to))){s.f(s.to);springs.delete(s);s.then?.()}else s.f(s.x)}}

document.body.innerHTML=`<div class="app"><canvas id="sky"></canvas>
<header class="air"><em class="logo"><span id="logo"></span>ARAvan</em><nav class="chips" aria-label="Каналы"></nav><span id="hdr"></span></header>
<div class="cols">
 <aside class="nav air"><div class="chs"><div id="pill"></div></div><h4>В сети</h4><div class="frs"></div><div id="road"></div>
  <div class="me"><span id="mypic"></span><div><b class="mynm" style="font-weight:650"></b><small id="myst"></small></div>
  <button class="ib" id="mic" aria-label="Микрофон">${ic('mic',20).replace('</svg>','<path class="strike" d="M3 3l18 18"/></svg>')}</button><button class="ib" id="ears" aria-label="Звук">${ic('ears',20).replace('</svg>','<path class="strike" d="M3 3l18 18"/></svg>')}</button><button class="ib" id="gear" aria-label="Настройки вида">${ic('tune',20)}</button></div></aside>
 <main class="sheet chat"><div class="hd"><h2></h2><p></p></div><div class="feed"><div id="talk"></div></div><div class="typing"><span class="dots"><i></i><i></i><i></i></span><span id="who"></span></div><form class="in"><input placeholder="" aria-label="Сообщение"><button class="ib" type="button" id="sm" aria-label="Реакция">${ic('smile',20)}</button><button class="ib" type="button" id="att" aria-label="Файл">${ic('clip',20)}</button></form></main>
 <section class="room air"><div class="hd"><h2>Костёр</h2><p id="cnt"></p></div><div class="tiles"></div><button class="go" id="go"></button></section>
 <aside class="sheet set"><div class="hd"><h2>Вид</h2></div><div class="tabs seg" id="tabs"></div><div class="body"></div></aside>
</div><canvas id="fx"></canvas></div>`;

const sky=new Scene($('#sky'));
const placeOf=()=>S.place==='own'||S.place==='pic'?CH[S.ch].p:S.place;
const hourOf=()=>{if(S.hour!=='clock')return S.hour;const h=new Date().getHours();return h<5||h>=22?'night':h<11?'morning':h<17?'day':'evening'};
const weatherOf=()=>{const w=S.weather==='own'?(S.place==='own'?CH[S.ch].w:'clear'):S.weather;return w==='clear'?'':w};
sky.a=sky.b=placeOf();sky.ha=sky.hb=hourOf();

// Lets a person's own picture stand in for the landscape.
const landscape=sky.frame.bind(sky);let own=null;
sky.frame=(dt,now,who,w,road)=>{if(S.place!=='pic'||!own)return landscape(dt,now,who,w,road);sky.size();sky.t=sky.ht=1;sky.e=1;const{x,W,H}=sky,k=Math.max(W/own.width,H/own.height)*1.04,q=sky.speed?Math.sin(now*.05)*.02:0;x.drawImage(own,(W-own.width*k)/2+q*W,(H-own.height*k)/2,own.width*k,own.height*k);if(w)sky.fall(dt,now,w)};

function look(){const r=document.documentElement.style,h=HOURS[hourOf()],lt=S.sheet==='light',near=PLACES[placeOf()].near,ac=S.ac||h.ac;
 const pan=lt?mix([251,248,243],hex(h.haze),.10):mix([21,16,31],hex(near),.06);
 r.setProperty('--pan',pan.map(Math.round).join(','));r.setProperty('--glass',S.glass/100);r.setProperty('--r',S.r+'px');r.setProperty('--fs',S.fs+'px');
 const a=hex(ac),lum=c=>{const f=v=>(v/=255)<=.03928?v/12.92:((v+.055)/1.055)**2.4;return .2126*f(c[0])+.7152*f(c[1])+.0722*f(c[2])};
 $('#logo').innerHTML=logo(S.logo,26);r.setProperty('--ac',ac);r.setProperty('--gr',css(ground(PLACES[placeOf()],4,h)));r.setProperty('--on',lum(a)>.3?'#1d1220':'#ffffff');
 $$('.sheet').forEach(s=>{s.classList.toggle('lt',lt);s.classList.toggle('dk',!lt)});
 $('.chat').classList.toggle('dense',S.dens==='dense');$('.chat').classList.toggle('bubbles',S.dens==='bubbles');
 document.body.classList.toggle('still',S.motion!=='all');$('.cols').classList.toggle('noset',!S.set);
 sky.speed={all:1,calm:.3,still:0}[S.motion];
 $('#mic').classList.toggle('muted',S.muted||S.deaf);$('#ears').classList.toggle('muted',S.deaf);
 $('#myst').textContent=S.status;$$('.mynm').forEach(n=>paintName(n,ME));dirty=true;save()}
let dirty=true;

// Names with a colour of their own; on a light sheet they get darker, or nobody reads them.
function paintName(n,k){const[a,b]=colsOf(k),lt=S.sheet==='light'&&n.closest('.sheet'),d=c=>css(lt?mix(hex(c),[29,20,40],.52):mix(hex(c),[255,255,255],.12));n.textContent=NAME[k];n.className=n.className.replace(/ ?shine/,'')+(k===ME&&S.shine?' shine':'');n.style.cssText+=`;background-image:linear-gradient(100deg,${d(a)},${d(b)} 50%,${d(a)});-webkit-background-clip:text;background-clip:text;-webkit-text-fill-color:transparent;text-shadow:none`}
const nm=k=>`<b class="nick" data-n="${k}"></b>`;
const paintNames=r=>$$('[data-n]',r).forEach(n=>paintName(n,n.dataset.n));

function still(place,hour,w,h,weather){const c=document.createElement('canvas');c.className='still';c.style.width=w+'px';c.style.height=h+'px';const host=el('<div style="position:absolute;left:-9999px;top:0"></div>');host.append(c);document.body.append(host);const s=new Scene(c);s.a=s.b=place;s.ha=s.hb=hour;s.cam=2.35;s.speed=0;s.frame(0,3,null,'');if(weather)s.frame(.001,3,null,weather);c.removeAttribute('style');host.remove();return c}

function message([k,t,text,x={}]){const m=el(`<article class="m ${k===ME?'mine':''}"><span class="p"></span><div class="b"><h3>${nm(k)}<time>${t}</time></h3>${text?'<p></p>':''}</div><i class="sweep"></i></article>`);
 $('.p',m).replaceWith(face(k,S.dens==='dense'?22:40,frameOf(k),()=>colsOf(k)));if(text)$('p',m).textContent=text;const b=$('.b',m);
 if(x.shot){const c=still(x.shot[0],x.shot[1],400,182);c.className='shot';b.append(c)}
 if(x.file)b.append(fileCard(...x.file));
 if(x.rx){const r=el('<div class="rx"></div>');x.rx.forEach(([e,n,my])=>r.append(reaction(e,n,my)));b.append(r)}
 paintNames(m);return m}
function reaction(e,n,my){const b=el(`<button class="${my?'my':''}" aria-label="Реакция ${e}">${e}<i><span>${n}</span></i></button>`);b.onclick=()=>{const on=b.classList.toggle('my'),was=n;n+=on?1:-1;const i=$('i',b);i.innerHTML=on?`<span>${was}</span><span>${n}</span>`:`<span>${n}</span><span>${was}</span>`;const h=i.clientHeight;spring(on?0:-h,on?-h:0,v=>$$('span',i).forEach(s=>s.style.transform=`translateY(${v}px)`),{then:()=>i.innerHTML=`<span>${n}</span>`});spring(1.25,1,v=>b.style.transform=`scale(${v})`,{k:420,c:13});if(on)burst(b,e)};return b}
const files=new Set();
function fileCard(name,size,run){const f=el(`<div class="file"><canvas></canvas><div><span></span><small></small></div></div>`);$('span',f).textContent=name;f.p=run?0:1;f.size=size;files.add(f);return f}
function drawFiles(t,dt){for(const f of files){if(!f.isConnected){files.delete(f);continue}if(f.done&&!f.redraw)continue;f.p=Math.min(1,f.p+dt/7*(.5+N1(t*2)));const c=$('canvas',f),W=c.clientWidth,H=64;c.width=W*2;c.height=H*2;const x=c.getContext('2d');x.scale(2,2);const h=HOURS[hourOf()],g=x.createLinearGradient(0,0,0,H);g.addColorStop(0,h.sky[1]);g.addColorStop(1,h.sky[3]);x.fillStyle=g;x.fillRect(0,0,W,H);const Y=q=>H-13-7*N2(q/70+3),col=ground(PLACES[placeOf()],3,h);
  const hillTo=(to,c)=>{x.beginPath();x.moveTo(0,H);for(let q=0;q<=to;q+=2)x.lineTo(q,Y(q));x.lineTo(to,H);x.fillStyle=c;x.fill()};hillTo(W,css(mix(col,[20,10,40],.45)));const X=28+(W-56)*f.p;hillTo(X,css(mix(col,[255,240,210],.12)));
  camel(x,X,Y(X)+2,38,f.p<1?t*9:0,'#fff3dc',S.ac||h.ac,{load:true,hop:f.jump||0});
  $('small',f).textContent=f.p<1?`${Math.round(parseInt(f.size)*f.p)} из ${f.size}`:f.size;if(f.p>=1){if(f.done===undefined&&f.live)spring(9,0,v=>f.jump=Math.max(0,v),{k:300,c:8});f.done=true}f.redraw=springs.size>0}}

function feed(dir){const t=$('#talk');t.replaceChildren(...TALK[S.ch].map(message));paintNames(t);bottom();$('.chat h2').textContent=CH[S.ch].n;$('.chat .hd p').textContent=CH[S.ch].t;$('.in input').placeholder=`Написать в «${CH[S.ch].n}»`;if(dir)spring(46*dir,0,v=>{t.style.transform=`translateX(${v}px)`;t.style.opacity=Math.max(0,1-Math.abs(v)/60)},{k:190,c:24});else{t.style.transform='';t.style.opacity=1}}
function add(k,text,x){const d=new Date(),m=message([k,`${d.getHours()}:${String(d.getMinutes()).padStart(2,'0')}`,text,x]);TALK[S.ch].push([k,'сейчас',text,x]);$('#talk').append(m);paintNames(m);$$('.file',m).forEach(f=>f.live=true);const h=m.offsetHeight;m.style.setProperty('--c',css(hex(colsOf(k)[0]),.26));m.style.overflow='hidden';
 spring(0,1,v=>{m.style.height=h*Math.max(0,v)+'px';m.style.marginTop=14*Math.max(0,v)+'px';bottom();m.style.opacity=Math.min(1,v*1.4);m.style.transform=`translateY(${(1-v)*18}px) scale(${.96+.04*v})`},{k:300,c:24,then:()=>{m.style.cssText='';bottom()}});
 if(S.motion==='all'){const s=$('.sweep',m);let q=0;loops.add(dt=>{q+=dt/.95;s.style.opacity=Math.sin(Math.min(1,q)*Math.PI);s.style.transform=`translateX(${-100+q*330}%)`;return q<1})}
 return m}
const loops=new Set(),bottom=()=>{const f=$('.feed');f.scrollTop=f.scrollHeight};

// Channels and friends.
CH.forEach((c,i)=>{const b=el(`<button class="ch">${ic(['chat','game','film','vol','book'][i],18)}<span>${c.n}</span></button>`);b.onclick=()=>go(i);$('.chs').append(b);const s=el(`<button>${c.n}</button>`);s.onclick=()=>go(i);$('.chips').append(s)});
const unread={1:3,4:1};delete unread[S.ch];
function marks(){$$('.ch').forEach((b,i)=>{b.classList.toggle('on',i===S.ch);b.classList.toggle('new',!!unread[i]);$('b',b)?.remove();if(unread[i]){const n=el(`<b>${unread[i]}</b>`);b.append(n)}});$$('.chips button').forEach((b,i)=>b.classList.toggle('on',i===S.ch))}
let pillAt=null;
function pill(from){const to=S.ch*38;pillAt?.stop();pillAt=spring(from*38,to,v=>{const p=$('#pill'),s=Math.min(.35,Math.abs(to-v)/160);p.style.transform=`translateY(${v}px) scaleY(${1+s*.6}) scaleX(${1-s*.1})`},{k:320,c:25})}
function go(i){if(i===S.ch)return;const was=S.ch,dir=i>was?1:-1;S.ch=i;delete unread[i];marks();pill(was);sky.go(placeOf(),dir);look();feed(dir);drawSet()}
function friends(){const f=$('.frs');f.replaceChildren(...online.filter(k=>k!==ME).map(k=>{const r=el(`<div class="fr">${nm(k)}<small>${room.includes(k)?ic('mic',13):''}${seen[k]||'на связи'}</small></div>`);r.prepend(face(k,26,frameOf(k),()=>colsOf(k)));return r}),...Object.entries(away).map(([k,s])=>{const r=el(`<div class="fr off">${nm(k)}<small>${s}</small></div>`);r.prepend(face(k,26,'none',()=>colsOf(k)));return r}));paintNames(f)}

// The voice room.
const loud={},voice={};
function tile(k,fresh){const[d,l]=TINT[k],t=el(`<div class="tile" data-k="${k}" style="background:${l};--d:${d}"><div class="floor"></div><div class="ring"></div><span class="pic"></span><span class="nm">${NAME[k]}${k===ME?ic('mic',14):''}</span></div>`);$('.pic',t).append(face(k,innerWidth<861?44:64,frameOf(k),()=>colsOf(k)));if(fresh)spring(0,1,v=>{t.style.flexGrow=Math.max(.001,v);t.style.opacity=Math.min(1,v*2)},{k:210,c:19});return t}
function seats(){$('.tiles').replaceChildren(...room.map(k=>tile(k)));count()}
function count(){const n=room.length;$('#cnt').textContent=n+(n===1?' человек':n<5?' человека':' человек');const g=$('#go'),inn=room.includes(ME);g.className='go'+(inn?' bye':'');g.innerHTML=inn?ic('leave',18)+'Выйти':ic('mic',18)+'Зайти'}
function join(k){if(room.includes(k))return;room.push(k);const t=tile(k,true);$('.tiles').append(t);count();friends();setTimeout(()=>enter(t,enterOf(k),colsOf(k)),430)}
function leave(k){room=room.filter(q=>q!==k);const t=$(`.tile[data-k="${k}"]`);count();friends();if(t)spring(1,0,v=>{t.style.flexGrow=Math.max(.001,v);t.style.opacity=Math.max(0,v);t.style.transform=`scale(${.8+.2*v})`},{k:240,c:26,then:()=>t.remove()})}
$('#go').onclick=()=>room.includes(ME)?leave(ME):join(ME);
let party=0;
function talkNow(t,dt){for(const k of online){const inn=room.includes(k)&&!(k===ME&&(S.muted||S.deaf)),turn=party>0||hash(7,Math.floor(t/2.6))*room.length|0;const on=inn&&S.motion!=='still'&&(party>0||room[turn]===k);const aim=on?Math.max(0,.2+.9*N1(t*7+k.charCodeAt(0)*9)*N2(t*2.3+k.length)):0;loud[k]=(loud[k]||0)+(aim-(loud[k]||0))*Math.min(1,dt*(aim>(loud[k]||0)?22:7))}
 party=Math.max(0,party-dt);for(const e of $$('.tile')){const v=loud[e.dataset.k]||0;$('.ring',e).style.opacity=Math.min(1,v*2.6);const a=colsOf(e.dataset.k)[0],f=$('.face',e);f.style.transform=`translateY(${-v*7}px) scale(${1+v*.09})`;$('.halo',f).style.boxShadow=`0 0 0 ${v*15}px ${css([255,255,255],.2)},0 0 0 ${v*30}px ${css([255,255,255],.1)}`}}

// Sparks and other fireworks above everything.
const fx=$('#fx'),fc=fx.getContext('2d'),bits=new Set();
const at=e=>{const r=e.getBoundingClientRect();return{x:r.left,y:r.top,w:r.width,h:r.height,cx:r.left+r.width/2,cy:r.top+r.height/2}};
const bit=(o)=>bits.add({life:1,age:0,vx:0,vy:0,g:0,r:3,drag:.6,rot:0,spin:0,...o});
function burst(e,emoji){if(S.motion!=='all')return;const r=at(e);for(let i=0;i<13;i++){const a=-Math.PI/2+(Math.random()-.5)*2.1,v=120+Math.random()*190;bit({x:r.x+16,y:r.cy,vx:Math.cos(a)*v,vy:Math.sin(a)*v,g:420,emoji,r:9+Math.random()*9,life:.9+Math.random()*.4,spin:(Math.random()-.5)*7})}}
function enter(e,kind,[a,b]){if(S.motion==='still')return;const r=at(e);if(!r.w)return;const f=$('.face',e);if(f&&S.motion==='all')spring(.2,1,v=>f.style.scale=v,{k:260,c:12});if(S.motion!=='all')return;
 const pop=(x,y,n,s,cs)=>{for(let i=0;i<n;i++){const q=i/n*TAU+Math.random()*.2,v=s*(.55+Math.random()*.5);bit({x,y,vx:Math.cos(q)*v,vy:Math.sin(q)*v,g:90,drag:1.9,r:1.6+Math.random()*2,color:cs[i%cs.length],life:.9+Math.random()*.5,tail:1})}};
 if(kind==='sparks')for(let i=0;i<46;i++)bit({x:r.cx+(Math.random()-.5)*r.w*.7,y:r.y+r.h,vx:(Math.random()-.5)*70,vy:-120-Math.random()*220,g:130,r:1.4+Math.random()*2.4,color:i%3?a:b,life:.9+Math.random()*.8,late:Math.random()*.35});
 if(kind==='salute')[[.28,.35,0],[.74,.26,.22],[.5,.55,.46]].forEach(([X,Y,d],i)=>setTimeout(()=>pop(r.x+r.w*X,r.y+r.h*Y,34,190,i&1?[b,'#fff']:[a,'#ffe9b0']),d*1000));
 if(kind==='blizzard')for(let i=0;i<90;i++){const q=Math.random()*TAU,R=r.w*(.35+.4*Math.random());bit({swirl:[r.cx,r.cy,q,R],r:1.2+Math.random()*2.6,color:'#fff',life:1.5+Math.random()*.5})}
 if(kind==='bolt'){const path=()=>{const p=[[r.cx+(Math.random()-.5)*50,r.y-30]];while(p.at(-1)[1]<r.cy+14)p.push([p.at(-1)[0]*.6+r.cx*.4+(Math.random()-.5)*44,p.at(-1)[1]+10+Math.random()*13]);return p};[0,.13].forEach(late=>bit({bolt:path(),color:b,life:.32,late,rect:r}));setTimeout(()=>pop(r.cx,r.cy,24,230,['#fff',b]),60)}
 if(kind==='camel')bit({ride:r,color:a,life:1.7})}
function drawFx(dt){if(!bits.size&&!fx.dirty)return;const d=Math.min(devicePixelRatio||1,2),W=innerWidth,H=innerHeight;if(fx.width!==W*d||fx.height!==H*d){fx.width=W*d;fx.height=H*d}fc.setTransform(d,0,0,d,0,0);fc.clearRect(0,0,W,H);fx.dirty=bits.size>0;
 for(const p of bits){if(p.late>0){p.late-=dt;continue}p.age+=dt/p.life;if(p.age>=1){bits.delete(p);continue}const o=1-p.age;
  if(p.swirl){const[cx,cy,q,R]=p.swirl,k=1-p.age**2,A=q+p.age*7;fc.globalAlpha=Math.sin(p.age*Math.PI);fc.fillStyle='#fff';fc.beginPath();fc.arc(cx+Math.cos(A)*R*k,cy+Math.sin(A)*R*k*.62,p.r,0,TAU);fc.fill();continue}
  if(p.bolt){const r=p.rect;fc.globalAlpha=o*.5;fc.fillStyle='#fff';fc.beginPath();fc.roundRect(r.x,r.y,r.w,r.h,S.r+2);fc.fill();fc.globalAlpha=Math.min(1,o*1.6);for(const[w,c]of[[9,p.color],[3,'#fff']]){fc.lineWidth=w;fc.strokeStyle=c;fc.lineJoin='round';fc.beginPath();p.bolt.forEach(([x,y])=>fc.lineTo(x,y));fc.stroke()}continue}
  if(p.ride){const r=p.ride,X=r.x-50+(r.w+100)*p.age;fc.save();fc.globalAlpha=1;fc.beginPath();fc.roundRect(r.x,r.y,r.w,r.h,S.r+2);fc.clip();for(let i=1;i<9;i++){const q=(p.age*9+i*.37)%1;fc.globalAlpha=(1-q)*.5;fc.fillStyle='#ffe9c6';fc.beginPath();fc.arc(X-26-i*7,r.y+r.h-8-q*12,2+q*7,0,TAU);fc.fill()}fc.globalAlpha=1;camel(fc,X,r.y+r.h-5,Math.min(78,r.h*.62),p.age*42,'#fff3dc',p.color,{hop:Math.abs(Math.sin(p.age*21))*8});fc.restore();continue}
  p.vy+=p.g*dt;p.vx*=1-p.drag*dt;p.vy*=1-p.drag*dt;p.x+=p.vx*dt;p.y+=p.vy*dt;p.rot+=p.spin*dt;fc.globalAlpha=Math.min(1,o*2.2);
  if(p.emoji){fc.save();fc.translate(p.x,p.y);fc.rotate(p.rot);fc.font=`${p.r*2}px "Segoe UI Emoji","Noto Color Emoji",system-ui`;fc.textAlign='center';fc.textBaseline='middle';fc.fillStyle='#fff';fc.fillText(p.emoji,0,0);fc.restore()}
  else if(p.tail){fc.strokeStyle=p.color;fc.lineWidth=p.r;fc.lineCap='round';fc.beginPath();fc.moveTo(p.x,p.y);fc.lineTo(p.x-p.vx*.05,p.y-p.vy*.05);fc.stroke()}
  else{fc.fillStyle=p.color;fc.beginPath();fc.arc(p.x,p.y,p.r*o,0,TAU);fc.fill()}}
 fc.globalAlpha=1}

// Settings.
const TABS={win:'Моё окно',me:'Я',move:'Движение'};
function seg(host,items,cur,pick){const keys=Object.keys(items),n=keys.length;host.classList.add('seg');host.replaceChildren(el('<i class="thumb"></i>'),...keys.map(k=>{const b=el(`<button type="button">${items[k]}</button>`);b.onclick=()=>{if(k===cur)return;const f=keys.indexOf(cur);cur=k;mark();spring(f,keys.indexOf(k),place,{k:340,c:26});pick(k)};b.k=k;return b}));const place=v=>{const t=$('.thumb',host);t.style.width=`calc((100% - 6px)/${n})`;t.style.transform=`translateX(${v*100}%)`},mark=()=>$$('button',host).forEach(b=>{b.classList.toggle('on',b.k===cur);b.setAttribute('aria-pressed',b.k===cur)});mark();place(keys.indexOf(cur));return host}
const newSeg=(...a)=>seg(el('<div></div>'),...a);
const h4=t=>el(`<h4>${t}</h4>`),note=t=>el(`<p class="n">${t}</p>`);
function slider(name,key,min,max,unit=''){const r=el(`<label class="row">${name}<input type="range" min="${min}" max="${max}" value="${S[key]}" aria-label="${name}"></label>`),i=$('input',r),f=()=>i.style.setProperty('--v',(i.value-min)/(max-min)*100+'%');f();i.oninput=()=>{S[key]=+i.value;f();look()};return r}
function pick(items,key,draw,cls='four',after){const g=el(`<div class="${cls}"></div>`);for(const k in items){const b=el(`<button type="button" class="opt"></button>`);const pic=draw?.(k);if(pic)b.append(pic);const name=items[k].n||items[k].name||items[k];if(cls==='four logos')b.ariaLabel=b.title=name;else b.append(name);b.k=k;b.onclick=()=>{S[key]=k;mark();spring(.9,1,v=>b.style.transform=`scale(${v})`,{k:420,c:14});after?.(k,b);look()};g.append(b)}const mark=()=>$$('.opt',g).forEach(b=>{b.classList.toggle('on',b.k===S[key]);b.setAttribute('aria-pressed',b.k===S[key])});mark();return g}
const swt=(name,key,f)=>{const r=el(`<div class="row" style="grid-template-columns:1fr auto">${name}<button type="button" class="swt" role="switch" aria-label="${name}"><i></i></button></div>`),b=$('button',r),set=v=>$('i',b).style.transform=`translateX(${v*18}px)`;const st=()=>{b.classList.toggle('on',S[key]);b.setAttribute('aria-checked',S[key])};st();set(+S[key]);b.onclick=()=>{S[key]=!S[key];st();spring(+!S[key],+S[key],set,{k:420,c:22});f?.();look()};return r};
const disc=(k)=>{const c=still('dunes',k,64,64);c.style.cssText='width:44px;height:44px;border-radius:50%';return c};
function drawSet(){seg($('#tabs'),TABS,S.tab,k=>{S.tab=k;drawBody(1);save()});drawBody()}
function drawBody(slide){const b=$('.set .body'),add=(...n)=>b.append(...n);b.replaceChildren();b.scrollTop=0;
 if(S.tab==='win'){
  add(h4('Место за окном'));const g=el('<div class="places"></div>'),opts={own:'У каждого канала своё',...Object.fromEntries(Object.entries(PLACES).map(([k,p])=>[k,p.name])),pic:'Своя картинка'};
  for(const k in opts){const p=el(`<button type="button" class="pl"><span>${opts[k]}</span></button>`);if(k==='own'){const w=el('<div style="position:absolute;inset:0;display:grid;grid-template-columns:repeat(5,1fr)"></div>');CH.forEach(c=>{const i=el('<div style="position:relative;overflow:hidden"></div>');const cv=still(c.p,hourOf(),110,74);cv.style.cssText='position:absolute;left:0;top:0;width:110px;height:74px';i.append(cv);w.append(i)});p.prepend(w)}else if(k==='pic'){p.style.background='var(--hi)';p.style.color='var(--tx)';p.style.textShadow='none';if(own){p.style.background=`center/cover url(${own.src})`;p.style.color='#fff'}}else p.prepend(still(k,hourOf(),160,74));
   const on=()=>$$('.pl',g).forEach(q=>q.classList.toggle('on',q===p));if(S.place===k)p.classList.add('on');
   p.onclick=()=>{const set=()=>{S.place=k;on();sky.go(placeOf(),1);look()};spring(.95,1,v=>p.style.transform=`scale(${v})`,{k:420,c:14});if(k!=='pic')return set();const f=el('<input type="file" accept="image/*">');f.onchange=()=>{const u=URL.createObjectURL(f.files[0]),i=new Image;i.onload=()=>{own=i;set();drawBody()};i.src=u};f.click()};g.append(p)}
  add(g,h4('Время суток'));add(pick({clock:'По часам',...HOURS},'hour',k=>disc(k==='clock'?(h=>h<5||h>=22?'night':h<11?'morning':h<17?'day':'evening')(new Date().getHours()):k),'four five',()=>{sky.hour(hourOf());setTimeout(()=>drawBody(),250)}));
  add(h4('Погода'));const w=el('<div class="pills"></div>');for(const k in WEATHER){const p=el(`<button type="button" class="${S.weather===k?'on':''}">${WEATHER[k]}</button>`);p.onclick=()=>{S.weather=k;$$('button',w).forEach(q=>q.classList.toggle('on',q===p));look()};w.append(p)}add(w);
  add(h4('Лист с перепиской'),newSeg({dark:'Тёмный',light:'Светлый'},S.sheet,k=>{S.sheet=k;look();paintNames(document)}));add(el('<div style="height:8px"></div>'),slider('Плотность','glass',55,100),slider('Скругление','r',0,24),slider('Размер текста','fs',13,18));
  const c=el(`<div class="col"><input type="color" value="${S.ac||HOURS[hourOf()].ac}" aria-label="Главный цвет">Главный цвет<button type="button" class="r" style="color:var(--tx);font-weight:600">Взять с неба</button></div>`);$('input',c).oninput=e=>{S.ac=e.target.value;look()};$('button',c).onclick=()=>{S.ac=null;look();$('input',c).value=HOURS[hourOf()].ac};add(c);
  add(h4('Сообщения'),newSeg({roomy:'Просторно',dense:'Плотно',bubbles:'Пузыри'},S.dens,k=>{S.dens=k;look();feed(1)}));
  add(h4('Логотип'),pick(LOGOS,'logo',k=>el(logo(k,52)),'four logos'))}
 if(S.tab==='me'){
  const card=el(`<div class="card"><div class="who"><span class="pic"></span><h3 class="mynm"></h3><p></p></div></div>`),bn=still(placeOf(),hourOf(),330,104,weatherOf());card.prepend(bn);const big=face(ME,72,S.frame,()=>colsOf(ME));$('.pic',card).append(big);$('p',card).textContent=S.status;add(card);
  add(note('<br>Так тебя видят друзья. Рамка, имя и появление едут к ним вместе с профилем.'));
  add(h4('Рамка'));add(pick(FRAMES,'frame',k=>face(ME,34,k,()=>colsOf(ME)),'four',k=>{big.frame=k;big.was=null;$$('.face').forEach(f=>{if(f.mine)f.frame=k});refreshMe()}));
  add(h4('Имя'));const c=el(`<div class="col"><input type="color" value="${S.c1}" aria-label="Первый цвет"><input type="color" value="${S.c2}" aria-label="Второй цвет">Два цвета имени и рамки</div>`);const[i1,i2]=$$('input',c);i1.oninput=()=>{S.c1=i1.value;look();paintNames(document)};i2.oninput=()=>{S.c2=i2.value;look();paintNames(document)};add(c,swt('Имя переливается','shine',()=>paintNames(document)));
  const t=el(`<input class="txt" maxlength="40" aria-label="Статус" placeholder="Чем занят">`);t.value=S.status;t.oninput=()=>{S.status=t.value;$('p',card).textContent=t.value;look()};add(h4('Статус'),t);
  add(h4('Появление в комнате'),note('Нажми, и увидишь его на карточке выше.'),pick(ENTER,'enter',null,'pills',(k)=>{b.scrollTo({top:0,behavior:'smooth'});setTimeout(()=>enter(card,k,colsOf(ME)),b.scrollTop>40?380:0)}))}
 if(S.tab==='move'){
  add(h4('Сколько движения'),newSeg({all:'Всё',calm:'Спокойно',still:'Без него'},S.motion,k=>{S.motion=k;look()}),el('<div style="height:10px"></div>'),note('Когда окно свёрнуто или в тени другого, всё замирает само и не тратит компьютер.'));
  add(h4('Попробуй'));const g=el('<div class="try"></div>');const go=(n,f)=>{const q=el(`<button type="button">${n}</button>`);q.onclick=()=>{spring(.93,1,v=>q.style.transform=`scale(${v})`,{k:420,c:14});f()};g.append(q)};
  go('Друг зашёл',()=>{const k=['anya','erjan','mira','borya','dasha'].find(k=>!room.includes(k));if(k)join(k);else{const q=room.find(k=>k!==ME);leave(q);setTimeout(()=>join(q),650)}});
  go('Друг вышел',()=>{const k=room.filter(k=>k!==ME).at(-1);if(k)leave(k)});go('Все говорят',()=>party=5);go('Сообщение',say);go('Файл',()=>add2('borya','',{file:['фото_с_дачи.zip','96 МБ',true]}));go('Реакция',()=>{const r=$$('.rx button').at(-1);if(r)r.click()});go('Сменить место',()=>$$('.ch')[(S.ch+1)%5].click());go('Караван бегом',()=>{sky.t=0;sky.a=sky.b;sky.dir=1;online.forEach((k,i)=>hop[k]=-i*.12)});add(g)}
 paintNames(b);$$('.mynm',b).forEach(n=>paintName(n,ME));if(slide)spring(24,0,v=>{b.style.transform=`translateY(${v}px)`;b.style.opacity=1-Math.abs(v)/28},{k:260,c:26});tagMine()}
const add2=add;
function tagMine(){$('#mypic').replaceChildren(face(ME,38,S.frame,()=>colsOf(ME)))}
function refreshMe(){tagMine();const t=$(`.tile[data-k="${ME}"] .pic`);if(t)t.replaceChildren(face(ME,innerWidth<861?44:64,S.frame,()=>colsOf(ME)));$$('.m.mine .face').forEach(f=>f.replaceWith(face(ME,S.dens==='dense'?22:40,S.frame,()=>colsOf(ME))))}
let said=0;
function say(){const[k,t]=CHAT[said++%CHAT.length];$('#who').textContent=`${NAME[k]} печатает`;$('.typing').classList.add('on');setTimeout(()=>{$('.typing').classList.remove('on');add(k,t);hop[k]=0},S.motion==='still'?300:1500)}
$('.in').onsubmit=e=>{e.preventDefault();const i=$('.in input'),t=i.value.trim();if(!t)return;i.value='';add(ME,t);hop[ME]=0;setTimeout(say,900)};
$('#sm').onclick=()=>{const r=$$('.rx button').at(-1);if(r)r.click()};$('#att').onclick=()=>add(ME,'',{file:['заметки.pdf','12 МБ',true]});
$('#mic').onclick=()=>{S.muted=!S.muted;if(!S.muted)S.deaf=false;look()};$('#ears').onclick=()=>{S.deaf=!S.deaf;look()};
$('#gear').onclick=()=>{S.set=!S.set;look()};

// The caravan: one camel for everyone who is online.
const hop={},walkers=online.map(k=>({k,dx:0,dt:0}));
addEventListener('pointermove',e=>{for(const w of walkers)w.near=w.x&&Math.hypot(e.clientX-w.x,e.clientY-w.y-10)<24});
addEventListener('pointerdown',e=>{const w=walkers.find(w=>w.near);if(w)hop[w.k]=0});
function caravan(dt,t){for(const w of walkers){w.dt=dt;w.rug=colsOf(w.k)[0];if(hop[w.k]!==undefined){hop[w.k]+=dt;if(hop[w.k]>.55)delete hop[w.k]}const h=hop[w.k];w.hop=(h>0?Math.sin(h/.55*Math.PI)*15:0)+(loud[w.k]||0)*7;w.chew=(loud[w.k]||0)>.12?Math.sin(t*22):0}return walkers}

let last=performance.now(),T=3;
function tick(now){requestAnimationFrame(tick);const dt=Math.min(.05,(now-last)/1000);last=now;if(dt<=0)return;T+=dt;stepSprings(dt);for(const f of loops)if(f(dt)===false)loops.delete(f);
 const moving=S.motion!=='still'||dirty||sky.t<1||sky.ht<1;if(S.motion==='still'){sky.t=sky.ht=1}
 if(moving){talkNow(T,dt);const p=innerWidth<861,r=p?{left:10,width:Math.min(innerWidth-20,300)}:at($('#road')),road=p?r:{left:r.x+6,width:r.w-12};sky.frame(S.motion==='still'?.0001:dt,T,caravan(dt,T),weatherOf(),road);drawFaces(S.motion==='all'?T:3);dirty=false}
 drawFiles(T,S.motion==='still'?1:dt);drawFx(dt)}
addEventListener('resize',()=>dirty=true);
$('#hdr').textContent='';marks();look();friends();seats();feed();drawSet();pill(S.ch);refreshMe();requestAnimationFrame(tick);
for(const s of(S.do||'').split(',').filter(Boolean))setTimeout(()=>$$('.try button').find(b=>b.textContent===s)?.click(),900);
