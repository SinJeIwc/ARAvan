// The chat: bubbles by default, pictures that come when they are asked for.
const ALBUMS={
 lake:{size:'5 фото, 18 МБ',here:false,of:[['sea','evening',1],['sea','morning',2],['peaks','morning',3],['peaks','evening',4],['sea','day',5]]},
 yard:{size:'3 фото, 9 МБ',here:true,of:[['steppe','evening',3],['steppe','day',7],['forest','evening',2]]},
 clip:{size:'Видео, 86 МБ',here:false,of:[['dunes','evening',6,'0:48']]}};
function album(name){
 const a=ALBUMS[name],n=a.of.length,wide=i=>n===1?'w6':n===5&&i<2||n===2||n===4?'w3':'w2';
 const box=el(`<div class="album" role="button" tabindex="0" aria-label="${a.size}">${a.of.map(([p,h,k,t],i)=>`<i class="${wide(i)} ${a.here?'in':''} ${t?'film':''}" data-t="${t||''}">${ic(t?'film':'pic',28)}<img alt="" src="${shot(p,h,k,n===1?760:480,330)}">${t?`<span class="play" hidden>${ic('play',22)}</span>`:''}</i>`).join('')}${a.here?'':`<span class="get">${ic('down',20,2.2)}${a.size}</span>`}</div>`);
 const open=()=>{if(a.here)return view(a.of.map(([place,hour,k,t])=>({src:shot(place,hour,k,1200,780),who:'anya',when:'сегодня, 19:05',film:t})),0);if(box.busy)return;box.busy=true;
  $('.get',box).remove();const c=el('<canvas></canvas>');box.append(c);const x=c.getContext('2d');let p=0;const tiles=$$('i',box);
  const step=dt=>{if(!box.isConnected){a.here=true;return false}p=Math.min(1,p+dt/(still?.01:2.3));const d=Math.min(2,devicePixelRatio||1),W=box.clientWidth,H=64;c.width=W*d;c.height=H*d;x.setTransform(d,0,0,d,0,0);x.fillStyle='rgba(14,8,28,.55)';x.fillRect(0,H-17,W,17);x.fillStyle=getComputedStyle(document.documentElement).getPropertyValue('--ac');x.fillRect(0,H-5,W*p,5);camel(x,14+(W-28)*p,H-4,46,p*46,'#fff3dc',PPL.vasya.c[0],{load:true});
   tiles.forEach((t,i)=>p>(i+1)/(n+.4)&&t.classList.add('in'));if(p<1)return true;tiles.forEach(t=>t.classList.add('in'));c.remove();a.here=true;$$('.play',box).forEach(b=>b.hidden=false);return false};loops.add(step)};
 box.onclick=e=>{const i=e.target.closest('i');open(i?[...box.children].indexOf(i):0)};box.onkeydown=e=>{if(e.key==='Enter')open()};if(a.here)$$('.play',box).forEach(b=>b.hidden=false);return box}
const TALK=[
 ['mira','18:40','Нашла у родителей коробку со старыми фотками. Мы там такие смешные'],
 ['erjan','18:44','Сканируй всё, даже то, где я с усами',null,'yard'],
 ['anya','19:05','Смотрите, что у меня за окном',null,'lake'],
 ['vasya','19:08','Смету на поездку посчитал',`<button class="fil" data-file>${`<span class="sq">${ic('file',21)}</span>`}<div>смета.xlsx<small>84 КБ</small></div>${ic('down',20,2)}</button>`],
 ['gena','19:10','Держите котика',`<div class="fil"><span class="sq">${ic('file',21)}</span><div>котик.jpg<small>1,2 МБ, это не картинка</small></div>${why('Внутри программа','Файл назван картинкой, но начинается как программа для Windows. Такое само не откроется и не покажется в чате. Если Гена её не посылал, его компьютер мог заразиться.','warn')}</div>`],
 ['borya','19:12','Кусок с пятничной игры',null,'clip']];
function chatView(){
 const c=S.chs[S.ch],r=el(`<div class="sheet"><div class="hd" style="--c:${c.c}">${ic(c.i,25,2)}<h2>${esc(c.n)}</h2><p>в сети 6 человек</p></div><div class="feed ${S.talk==='roomy'?'roomy':''}"></div><div class="wr"><input id="write" placeholder="Написать в «${esc(c.n)}»" aria-label="Сообщение"><button class="ib" aria-label="Прикрепить файл">${ic('clip')}</button><button class="ib" aria-label="Отправить">${ic('send',20,2.2)}</button></div></div>`),feed=$('.feed',r);
 const say=([k,t,text,html,al])=>{const m=el(`<div class="m ${k===ME?'mine':''}"><span class="pic"></span><div class="bub"><h3 style="color:color-mix(in srgb,${PPL[k].c[0]} 72%,var(--tx))">${NAME[k]}${tag(k)}<time>${t}</time></h3><p>${esc(text)}</p>${html||''}</div></div>`);$('.pic',m).replaceWith(face(k,42,PPL[k].f,()=>PPL[k].c));if(al)$('.bub',m).append(album(al));feed.append(m)};
 (S.ch?TALK.slice(0,1):TALK).forEach(say);
 feed.onclick=e=>{const f=e.target.closest('[data-file]');if(!f||f.done)return;f.done=true;f.lastElementChild.outerHTML=ic('check',20,2.4);$('small',f).textContent='84 КБ, лежит в «Загрузках»';toast('Сохранено в «Загрузки»')};
 const send=()=>{const i=$('#write',r),v=i.value.trim();if(!v)return;say([ME,'19:14',v]);i.value='';feed.scrollTop=feed.scrollHeight};
 $('#write',r).onkeydown=e=>{if(e.key==='Enter')send()};$$('.wr .ib',r)[1].onclick=send;
 requestAnimationFrame(()=>feed.scrollTop=feed.scrollHeight);return r}
/// Pictures over the whole window. Loading and keeping are two things.
function view(all,at=0){
 const v=el(`<div class="view" role="dialog" aria-label="Просмотр"><div class="bar"><div></div><button class="b2" id="keep">${ic('down',18,2)}Сохранить на компьютер</button><button class="ib" id="shut" aria-label="Закрыть" style="color:#fff">${ic('x',22)}</button></div><div class="reel" tabindex="0">${all.map(p=>`<div><img alt="" src="${p.src}">${p.film?`<span class="play">${ic('play',22)}</span>`:''}</div>`).join('')}</div>${all.length>1?`<button class="go" style="left:16px" aria-label="Назад">${ic('left',24)}</button><button class="go" style="right:16px" aria-label="Дальше">${ic('right',24)}</button>`:''}</div>`),reel=$('.reel',v);
 const now=()=>Math.round(reel.scrollLeft/reel.clientWidth),name=()=>{const p=all[now()]||all[0];$('.bar div',v).innerHTML=`${NAME[p.who]}<small>${p.when}${all.length>1?`, ${now()+1} из ${all.length}`:''}</small>`};
 const to=n=>reel.scrollTo({left:Math.max(0,Math.min(all.length-1,n))*reel.clientWidth,behavior:still?'auto':'smooth'}),key=e=>{if(e.key==='ArrowRight')to(now()+1);if(e.key==='ArrowLeft')to(now()-1);if(e.key==='Escape')shut()},shut=()=>{v.remove();removeEventListener('keydown',key);document.body.classList.remove('busy')};
 reel.onscroll=name;$('#shut',v).onclick=shut;$('#keep',v).onclick=()=>toast('Сохранено в «Загрузки»');const g=$$('.go',v);if(g[0]){g[0].onclick=()=>to(now()-1);g[1].onclick=()=>to(now()+1)}
 document.body.append(v);document.body.classList.add('busy');addEventListener('keydown',key);reel.scrollLeft=at*reel.clientWidth;name()}
