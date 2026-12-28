// What all screens of the mockup share: small helpers, icons, friends, places.
const $=(q,r=document)=>r.querySelector(q),$$=(q,r=document)=>[...r.querySelectorAll(q)];
const el=h=>{const t=document.createElement('template');t.innerHTML=h.trim();return t.content.firstElementChild};
const still=matchMedia('(prefers-reduced-motion:reduce)').matches;
const esc=s=>String(s).replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));

Object.assign(I,{
 gear:'<circle cx="12" cy="12" r="3.2"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-2.9 1.2V21a2 2 0 0 1-4 0v-.1A1.7 1.7 0 0 0 7 19.6l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1A1.7 1.7 0 0 0 3 14H3a2 2 0 0 1 0-4h.1a1.7 1.7 0 0 0 1.2-2.9l-.1-.1A2 2 0 1 1 7 4.2l.1.1A1.7 1.7 0 0 0 10 3.1V3a2 2 0 0 1 4 0v.1a1.7 1.7 0 0 0 2.9 1.2l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1A1.7 1.7 0 0 0 20.9 10H21a2 2 0 0 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z"/>',
 pen:'<path d="M12 20h9M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>',info:'<circle cx="12" cy="12" r="10"/><path d="M12 16v-5M12 8h.01"/>',
 warn:'<path d="m21.7 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3ZM12 9v4M12 17h.01"/>',
 check:'<path d="M20 6 9 17l-5-5"/>',left:'<path d="m15 18-6-6 6-6"/>',right:'<path d="m9 18 6-6-6-6"/>',
 user:'<circle cx="12" cy="8" r="4.5"/><path d="M4 21a8 8 0 0 1 16 0"/>',users:'<circle cx="9" cy="8" r="4"/><path d="M2 21a7 7 0 0 1 14 0M16 4.2a4 4 0 0 1 0 7.6M22 21a7 7 0 0 0-4-6.3"/>',
 paint:'<path d="M12 22a10 10 0 1 1 10-10c0 2.8-2 4-4 4h-2.5a2 2 0 0 0-1.5 3.3c.8 1 .2 2.7-2 2.7Z"/><path d="M7.5 12h.01M10 7.5h.01M15 7.5h.01"/>',
 disk:'<ellipse cx="12" cy="5.5" rx="8.5" ry="3"/><path d="M3.5 5.5v13c0 1.7 3.8 3 8.5 3s8.5-1.3 8.5-3v-13M3.5 12c0 1.7 3.8 3 8.5 3s8.5-1.3 8.5-3"/>',
 pc:'<rect x="2" y="3.5" width="20" height="13" rx="2"/><path d="M8 21h8M12 16.5V21"/>',laptop:'<rect x="4" y="4" width="16" height="11.5" rx="2"/><path d="M2 20h20"/>',
 badge:'<path d="M12 2.5 20 6v6c0 5-3.5 8.3-8 9.5C7.5 20.3 4 17 4 12V6Z"/><path d="m9 12 2.2 2.2L15.5 10"/>',
 wave:'<path d="M3 10v4M7.5 6v12M12 3v18M16.5 8v8M21 10.5v3"/>',pic:'<rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="8.5" cy="9.5" r="1.6"/><path d="m4 18 5.5-5.5 3.5 3.5 3-3L21 17"/>',
 play:'<path d="M8 5.5v13l10.5-6.5Z" fill="currentColor"/>',star:'<path d="m12 3 2.7 5.7 6.300.8-4.6 4.3 1.2 6.2-5.6-3.1L6.4 20l1.2-6.2L3 9.5l6.3-.8Z"/>',
 sun:'<circle cx="12" cy="12" r="4.2"/><path d="M12 2v2.5M12 19.5V22M2 12h2.5M19.5 12H22M5 5l1.7 1.7M17.3 17.3 19 19M5 19l1.7-1.7M17.3 6.7 19 5"/>',
 music:'<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>',tent:'<path d="M12 4 3 20h18ZM12 4l-1.5-2M12 4l1.5-2M12 12l-4.2 8M12 12l4.2 8"/>',
 fire:'<path d="M12 22c4 0 7-2.8 7-6.8 0-4.7-3.5-6-4.3-11.2-3 1.5-4.2 4.3-3.7 7-1.5-.5-2-1.8-2-3-2.5 2-4 4.4-4 7.2C5 19.2 8 22 12 22Z"/>',
 heart:'<path d="M12 20.5S3 15 3 8.8A4.8 4.8 0 0 1 12 6.5a4.8 4.8 0 0 1 9 2.3C21 15 12 20.5 12 20.5Z"/>',cup:'<path d="M4 9h13v6a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5ZM17 10h1.5a2.7 2.7 0 0 1 0 5.5H17M8 2.5v3M12.5 2.5v3"/>',
 ball:'<circle cx="12" cy="12" r="9.5"/><path d="M2.5 12h19M12 2.5v19M5.3 5.3c3.6 3.7 3.6 9.7 0 13.4M18.7 5.3c-3.6 3.7-3.6 9.7 0 13.4"/>',car:'<path d="M4 17v-4l2-6.5h12l2 6.5v4ZM4 13h16"/><circle cx="7.5" cy="17" r="2"/><circle cx="16.5" cy="17" r="2"/>',
 paw:'<ellipse cx="7" cy="9" rx="1.9" ry="2.6"/><ellipse cx="12" cy="6.5" rx="1.9" ry="2.6"/><ellipse cx="17" cy="9" rx="1.9" ry="2.6"/><path d="M12 12.5c-3 0-5.5 2.7-5.5 5 0 3 3.5 2 5.5 2s5.5 1 5.5-2c0-2.3-2.5-5-5.5-5Z"/>',
 code:'<path d="m8 6-6 6 6 6M16 6l6 6-6 6"/>',cam:'<path d="M3 8a2 2 0 0 1 2-2h2.5L9 3.5h6L16.5 6H19a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/><circle cx="12" cy="13" r="4"/>',
 moon:'<path d="M20 14.5A8.5 8.5 0 1 1 9.5 4 7 7 0 0 0 20 14.5Z"/>',leaf:'<path d="M5 19C4 9 10 4 20 4c0 10-5 16-13 14.5M5 21c1-5 4-8.5 9-11"/>',
 send:'<path d="M12 19V5M6 11l6-6 6 6"/>',trash:'<path d="M4 6.5h16M9 6.5V4h6v2.5M6 6.5 7 21h10l1-14.5M10 11v5.5M14 11v5.5"/>'});
const PICK=['chat','sun','game','film','music','tent','fire','heart','star','cup','ball','car','paw','book','code','cam','moon','leaf'];
const TONES=['#ffb765','#ff8a78','#ff9ad5','#b79cff','#8fb4ff','#5fd6ea','#5fdba0','#ffe06b'];

const ME='vasya';
const PPL={anya:{c:['#ff7aa8','#ffb36b'],f:'fire'},borya:{c:['#6f9bff','#8fe0ff'],f:'pixels'},vasya:{c:['#ff9a4c','#ffd36b'],f:'caravan'},gena:{c:['#46c7b2','#b5efc9'],f:'none'},dasha:{c:['#b79cff','#ff9ad5'],f:'aurora'},erjan:{c:['#3fcf9f','#ffe06b'],f:'none'},mira:{c:['#ff9fb8','#ffe3a0'],f:'petals'},lyosha:{c:['#5fd6ea','#a7b8ff'],f:'none'}};
const RIGHTS=[
 ['Каналы и комнаты',[['make','Создавать и менять','Имя, иконка, цвет и место за окном.'],['drop','Удалять','Вместе с каналом у всех пропадает его переписка.']]],
 ['Люди',[['invite','Приглашать друзей','Создавать ссылки и отменять свои. Одна ссылка пускает одного человека.'],['judge','Приостанавливать и убирать людей','Кроме тех, кто стал админом раньше.',1],['give','Создавать и раздавать роли','',1]]],
 ['Порядок',[['clean','Удалять чужие сообщения и снимки',''],['ban','Запрещать файлы','Запрещённый файл стирается у всех.']]],
 ['Истории',[['story','Создавать и менять события','Добавлять свои снимки может каждый и без этого.']]]];
const S={view:'chat',ch:0,talk:'bubbles',hour:'evening',tab:'me',role:2,
 chs:[{n:'Общий',i:'sun',c:'#ffb765',p:'dunes'},{n:'Игры',i:'game',c:'#8fb4ff',p:'peaks',b:3},{n:'Кино',i:'film',c:'#b79cff',p:'forest'},{n:'Музыка',i:'music',c:'#5fd6ea',p:'sea'},{n:'Поездка',i:'tent',c:'#5fdba0',p:'steppe'}],
 rooms:[{n:'Костёр',i:'fire',c:'#ff8a78',p:'dunes'},{n:'Тихая',i:'moon',c:'#b79cff',p:'forest'}],
 stories:true,
 roles:[{n:'Создатель',c:'#ffe06b',who:['vasya'],all:true,boss:true},{n:'Админ',c:'#ff8a78',who:['anya'],all:true},{n:'Проводник',c:'#ffb765',who:['borya'],can:['make','drop','invite','story']},{n:'Летописец',c:'#5fd6ea',who:['mira'],can:['story']},{n:'Все друзья',c:'#beb8c4',who:Object.keys(PPL),can:['story'],base:true}]};
const roleOf=k=>S.roles.find(r=>!r.base&&r.who.includes(k));
const tag=k=>{const r=roleOf(k);return r?`<span class="role" style="--c:${r.c}">${esc(r.n)}</span>`:''};

/// A picture as if taken there: the place, the hour and a number for the rest.
const shots={};
function shot(place,hour,n=1,w=480,h=330,weather){
 return shots[[place,hour,n,w,h]]??=(()=>{const c=document.createElement('canvas');c.width=w;c.height=h;const s=new Scene(c);s.size=()=>{s.W=w;s.H=h};
  s.a=s.b=place;s.ha=s.hb=hour;s.t=s.ht=1;s.cam=n*2.37;const walkers=n%3===0?Object.values(PPL).slice(0,2+n%4).map((p,k)=>({dx:0,dt:0,step:k*1.7+n,rug:p.c[0],size:1.3})):null;
  s.frame(.0001,n*1.7,walkers,weather,{left:w*.1,width:w*.8});return c.toDataURL('image/jpeg',.86)})()}
/// A canvas on which a place lives. `go` changes it with a journey.
function vista(canvas,place,hour=S.hour,weather){const s=new Scene(canvas);s.a=s.b=place;s.ha=s.hb=hour;s.fall_=weather;live.add(s);return s}
const live=new Set(),loops=new Set();

/// An explanation that appears only when one asks for it.
const why=(title,text,icon='info')=>`<button class="why ${icon==='warn'?'warn':''}" type="button" data-t="${esc(title)}" data-x="${esc(text)}" aria-label="Подробнее: ${esc(title)}">${ic(icon,18,2)}</button>`;
let tip;
const hush=()=>{tip?.remove();$('.why.on')?.classList.remove('on');tip=null};
addEventListener('click',e=>{const b=e.target.closest('.why'),same=b?.classList.contains('on');if(tip&&!e.target.closest('.tip'))hush();if(!b||same)return;e.preventDefault();b.classList.add('on');
 tip=el(`<div class="tip" role="status"><b>${b.dataset.t}</b>${b.dataset.x}</div>`);document.body.append(tip);
 const r=b.getBoundingClientRect(),w=tip.offsetWidth,h=tip.offsetHeight,x=Math.max(12,Math.min(innerWidth-w-12,r.left+r.width/2-w/2)),up=r.bottom+h+16>innerHeight,a=r.left+r.width/2-x;
 tip.style.cssText=`left:${x}px;top:${up?r.top-h-10:r.bottom+10}px;--ax:${a}px;--at:${up?h-7+'px':'-6px'};--ox:${a}px;--oy:${up?'100%':'0'}`},true);
addEventListener('scroll',hush,true);
const toast=t=>{$('.toast')?.remove();const n=el(`<div class="toast" role="status">${esc(t)}</div>`);document.body.append(n);setTimeout(()=>n.remove(),2600)};
const toggle=(on,label,extra='')=>`<button class="sw" type="button" role="switch" aria-checked="${!!on}" aria-label="${esc(label)}" ${extra}></button>`;
const seg=(items,now,name)=>`<div class="seg" role="group" aria-label="${name}" data-seg="${name}">${items.map(([k,n])=>`<button type="button" data-k="${k}" class="${k===now?'on':''}" aria-pressed="${k===now}">${n}</button>`).join('')}</div>`;
const pick=(root,f)=>root.addEventListener('click',e=>{const b=e.target.closest('.seg button');if(!b)return;$$('button',b.parentNode).forEach(o=>{o.classList.toggle('on',o===b);o.setAttribute('aria-pressed',o===b)});f(b.parentNode.dataset.seg,b.dataset.k)});
