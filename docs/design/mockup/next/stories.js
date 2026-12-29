// Stories: the shared album. Every meeting is a stop on the road, and the
// caravan walks from one to the next. The land and the hour change on the way.
const EVENTS=[
 {n:'Новый год у Ани',d:'31 декабря 2025',m:'дек ’25',at:3,p:'peaks',h:'night',w:'snow',ps:['peaks','forest'],who:['anya','borya','vasya','dasha'],size:'64 снимка, 5 видео'},
 {n:'Концерт в парке',d:'16 мая 2026',m:'май',at:33,p:'steppe',h:'evening',w:'',who:['mira','gena'],size:'22 снимка, 9 видео'},
 {n:'Поход к озеру',d:'20–21 июня 2026',m:'июнь',at:44,p:'forest',h:'morning',w:'',ps:['forest','sea','peaks'],who:['vasya','erjan','lyosha','anya'],size:'118 снимков, 3 видео'},
 {n:'Море',d:'3–9 августа 2026',m:'авг',at:58,p:'sea',h:'day',w:'',ps:['sea','sea','dunes'],who:['dasha','mira','vasya','borya','gena'],size:'240 снимков, 17 видео'},
 {n:'Дача у Миры',d:'12 сентября 2026',m:'сен',at:72,p:'forest',h:'evening',w:'fireflies',who:['mira','anya','erjan'],size:'48 снимков, 2 видео'},
 {n:'День рождения Гены',d:'5 декабря 2026',m:'дек ’26',at:96,p:'dunes',h:'night',w:'',who:['gena','vasya','lyosha'],size:'31 снимок, 6 видео'}];
let stop=5,mode='road';
const heads=(who,s=26)=>`<span class="fs" role="img" aria-label="Снимали: ${who.map(k=>NAME[k]).join(', ')}">${who.map(k=>av(k,s)).join('')}</span>`;
const pile=e=>[1,2,3].map(n=>`<img alt="" src="${shot(e.p,e.h==='night'&&n<3?'evening':e.h,n+stopSeed(e),420,300,e.w)}">`).join('');
const stopSeed=e=>EVENTS.indexOf(e)*4+1;
function storiesView(){
 const r=el(`<div class="air st"><div class="hd"><h2>Истории</h2>${seg([['road','Дорога'],['all','Все снимки']],mode,'mode')}<p>523 снимка за год</p><div class="r"><button class="b2" id="event">${ic('plus',18,2.2)}<span>Событие</span></button><button class="b1" id="add">${ic('pic',18,2)}<span>Добавить снимки</span></button></div></div></div>`);
 const fill=()=>{[...r.children].slice(1).forEach(n=>n.remove());r.append(...(mode==='road'?road():[everything()]))};
 pick(r,(_,k)=>{mode=k;fill()});$('#event',r).onclick=()=>newEvent();$('#add',r).onclick=()=>addShots();requestAnimationFrame(fill);return r}
function road(){
 const w=el(`<div class="way" tabindex="0" aria-label="События по порядку">${EVENTS.map((e,i)=>`<button class="stop" data-i="${i}"><span class="pics">${pile(e)}</span><h3>${esc(e.n)}</h3><p>${e.d}</p><p>${e.size}</p>${heads(e.who)}</button>`).join('')}</div>`);
 const line=el(`<div class="line2">${EVENTS.map((e,i)=>`<button data-i="${i}" style="left:${e.at}%" aria-label="${esc(e.n)}, ${e.d}">${e.m}</button>`).join('')}</div>`),go=['left','right'].map((d,k)=>el(`<button class="go" style="${d}:4px" aria-label="${k?'Следующее':'Предыдущее'} событие">${ic(d,24)}</button>`));
 const wide=()=>$('.stop',w).offsetWidth,to=(i,how='smooth')=>w.scrollTo({left:Math.max(0,Math.min(EVENTS.length-1,i))*wide(),behavior:still?'auto':how});
 let was=null;const on=()=>{if(!w.isConnected)return;const i=Math.round(w.scrollLeft/wide()),dx=was===null?0:w.scrollLeft-was;was=w.scrollLeft;sky.cam+=dx/innerHeight*.9;sky.push=Math.min(3,Math.abs(dx)/9);$$('.stop',w).forEach((s,k)=>s.classList.toggle('on',k===i));$$('button',line).forEach((s,k)=>s.classList.toggle('on',k===i));if(i!==stop||!w.set){w.set=true;stop=i;travel(EVENTS[i],Math.sign(dx)||1)}};
 w.onscroll=on;w.addEventListener('wheel',e=>{if(Math.abs(e.deltaY)>Math.abs(e.deltaX)){e.preventDefault();if(!w.wait){w.wait=true;setTimeout(()=>w.wait=false,380);to(stop+Math.sign(e.deltaY))}}},{passive:false});
 w.onkeydown=e=>{if(e.key==='ArrowRight'||e.key==='ArrowLeft'){e.preventDefault();to(stop+(e.key==='ArrowRight'?1:-1))}};
 w.onclick=e=>{const s=e.target.closest('.stop');if(!s)return;+s.dataset.i===stop?openEvent(stop):to(+s.dataset.i)};line.onclick=e=>{const b=e.target.closest('button');if(b)to(+b.dataset.i)};go[0].onclick=()=>to(stop-1);go[1].onclick=()=>to(stop+1);
 requestAnimationFrame(()=>{to(stop,'auto');on()});return[w,...go,line]}
const travel=(e,dir)=>{sky.go(e.p,dir);sky.hour(e.h);S.weather=e.w;accent(e.h)};

const SPAN=[1.5,1,1.3,1.5,1.5,.75,1.5,1.1,1.5,1.35,1,1.5,.75,1.5,1.2,1.5];
function snaps(e,from,n,hours){return Array.from({length:n},(_,k)=>{const i=from+k,who=e.who[i%e.who.length],h=hours[Math.min(hours.length-1,Math.floor(k/n*hours.length))];return{w:SPAN[(i*5+from)%SPAN.length],src:shot((e.ps||[e.p])[i%(e.ps||[0]).length],h,i+stopSeed(e)*2,560,370,e.w),who,when:`${e.d.replace(/^\d+–/,'')}, ${10+((i*3)%12)}:${String((i*17)%60).padStart(2,'0')}`,film:i%7===5?`0:${12+i}`:'',ppl:i%4===2?e.who.slice(0,SPAN[(i*5+from)%SPAN.length]>1.2?3:2):null,only:i%11===5}})}
const wall=list=>{const g=el(`<div class="grid">${list.map((p,i)=>`<button class="ph ${p.film?'film':''}" data-i="${i}" data-t="${p.film}" style="--w:${p.w}" aria-label="${NAME[p.who]}, ${p.when}"><img alt="" loading="lazy" src="${p.src}">${p.ppl?`<span class="ppl">${p.ppl.map(k=>av(k,64)).join('')}</span>`:''}${p.film?`<span class="play">${ic('play',20)}</span>`:''}${p.only?`<span class="only">только у ${({anya:'Ани',borya:'Бори',vasya:'тебя',gena:'Гены',dasha:'Даши',erjan:'Эржана',mira:'Миры',lyosha:'Лёши'})[p.who]}</span>`:''}<span class="by">${av(p.who,26)}</span></button>`).join('')}</div>`);g.onclick=e=>{const b=e.target.closest('.ph');if(b)view(list,+b.dataset.i)};return g};
function openEvent(i){
 const e=EVENTS[i],days=e.d.includes('–')?[['20 июня, суббота',11,['morning','day','evening']],['21 июня, воскресенье',7,['morning','day']]]:[[e.d.replace(/ \d{4}$/,''),14,[e.h==='night'?'evening':e.h,e.h]]];
 if(e.n==='Море')days.splice(0,2,['3 августа, понедельник',6,['day','evening']],['5 августа, среда',9,['morning','day','evening']],['9 августа, воскресенье',5,['morning','day']]);
 const r=el(`<div class="sheet"><div class="cover"><canvas></canvas><div class="top"><button class="b2" id="back">${ic('left',18,2.2)}К дороге</button><button class="ib" id="more" aria-label="Изменить событие">${ic('pen',18,2)}</button></div><h2>${esc(e.n)}</h2><div class="row"><span>${e.d}</span><span>${e.size}</span>${heads(e.who,28)}</div></div><div class="wall"></div><div style="position:absolute;right:22px;bottom:66px"><button class="b1" id="add" style="box-shadow:0 12px 34px rgba(4,1,12,.45)">${ic('plus',18,2.2)}Добавить снимки</button></div></div>`),box=$('.wall',r);
 let from=0;for(const[d,n,h]of days){box.append(el(`<h3>${d}<small>${n} снимков</small></h3>`),wall(snaps(e,from,n,h)));from+=n}
 box.append(el(`<h3>Без даты<small>3 снимка</small>${why('Откуда берётся дата','Камера записывает её внутрь снимка. Мессенджеры при пересылке эту запись стирают, поэтому лучше добавлять снимки прямо с телефона или камеры. Дату можно поставить и руками.')}</h3>`),wall(snaps(e,from,3,[e.h==='night'?'evening':e.h])));
 vista($('.cover canvas',r),e.p,e.h).cam=5+i;travel(e,1);$('#back',r).onclick=()=>show('stories');$('#add',r).onclick=()=>addShots(e);$('#more',r).onclick=()=>newEvent(e);
 const st=$('#stage');st.replaceChildren(r)}
function everything(){
 const r=el(`<div class="sheet"><div class="wall"></div></div>`),box=$('.wall',r);
 for(const e of[...EVENTS].reverse()){box.append(el(`<h3>${e.d}<small>${esc(e.n)}</small></h3>`),wall(snaps(e,0,8,[e.h==='night'?'evening':e.h,e.h])))}return r}
