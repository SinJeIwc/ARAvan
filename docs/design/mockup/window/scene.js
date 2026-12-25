// The road the group travels: every channel is a place on it, friends who are
// online walk as a caravan, and the sky follows the clock.
const hex=c=>[1,3,5].map(i=>parseInt(c.slice(i,i+2),16));
const mix=(a,b,t)=>a.map((v,i)=>v+(b[i]-v)*t);
const css=(c,a=1)=>`rgba(${c.map(v=>Math.round(v)).join(',')},${a})`;
const noise=s=>{const r=rng(s),a=Array.from({length:256},r);return x=>{const i=Math.floor(x),f=x-i,u=f*f*(3-2*f);return a[i&255]*(1-u)+a[i+1&255]*u}};
const hash=(s,i)=>{const x=Math.sin(i*127.1+s*311.7)*43758.5453;return x-Math.floor(x)};

const HOURS={
 morning:{name:'Утро',sky:['#33406f','#8d6a9d','#f0a08c','#ffdfb0'],haze:'#f6bd9f',light:[.98,.80,.80],sun:[.24,.60,.042,'#fff3d6','#ffcf9a'],stars:.12,ac:'#ffc09a'},
 day:{name:'День',sky:['#2b76be','#4f9ddb','#9ccdec','#e3f2ee'],haze:'#bcdeea',light:[1,1,1],sun:[.70,.20,.036,'#fffdf0','#fff3c4'],stars:0,ac:'#ffd873'},
 evening:{name:'Вечер',sky:['#271a49','#6d2b66','#e2553f','#ffb95e'],haze:'#f07f4c',light:[1,.60,.56],sun:[.155,.655,.062,'#fff0c2','#ffb14d'],stars:.25,ac:'#ffb765'},
 night:{name:'Ночь',sky:['#060a1c','#0d1735','#1a2c58','#345189'],haze:'#2b467a',light:[.30,.36,.60],sun:[.16,.17,.030,'#f4f1dc','#93a9dc'],stars:1,ac:'#a9c1ff'}};

const N1=noise(3),N2=noise(8),N3=noise(21);
const dune=(s,w)=>u=>{u=u/w+s;const i=Math.floor(u),p=u-i,a=.5+.5*hash(s,i);return a*(p<.62?Math.pow(Math.sin(p/.62*Math.PI/2),1.7):Math.pow(Math.cos((p-.62)/.38*Math.PI/2),1.25))};
const peaks=(s,w)=>u=>{u=u/w+s;const i=Math.floor(u),f=u-i,h=k=>(k&1?.12+.25*hash(s,k):.6+.4*hash(s,k));return h(i)+(h(i+1)-h(i))*f+.035*(N3(u*9)-.5)};
const hill=(s,w)=>u=>.25+.75*N1(u/w+s*7);
const flat=(s,w)=>u=>.35+.18*N2(u/w+s*5);
const PLACES={
 dunes:{name:'Барханы',far:'#f3c58b',near:'#b4632f',amp:[.10,.13,.13,.10,.09],f:[dune(1,.62),dune(2,.8),dune(3,.95),dune(4,1.25),dune(5,1.5)],deco:'dune'},
 peaks:{name:'Горы',far:'#a9bfd8',near:'#33503f',amp:[.30,.24,.12,.09,.08],f:[peaks(2,.19),peaks(5,.24),hill(3,.35),hill(4,.55),hill(5,.7)],deco:'snow'},
 forest:{name:'Лес',far:'#9fc4b4',near:'#1c4a3b',amp:[.17,.16,.13,.10,.08],f:[hill(1,.5),hill(2,.45),hill(6,.5),hill(4,.65),hill(8,.8)],deco:'firs'},
 sea:{name:'Море',far:'#8fc3dd',near:'#e0b27a',amp:[.10,.05,.02,.07,.08],f:[u=>Math.max(0,hill(9,.3)(u)*1.6-.9),u=>0,u=>.2*Math.sin(u*22),flat(4,.6),dune(8,1.6)],deco:'sea'},
 steppe:{name:'Степь',far:'#bcd6a0',near:'#4b7a34',amp:[.24,.13,.12,.09,.08],f:[peaks(9,.26),hill(2,.6),hill(7,.7),flat(4,.8),hill(3,.9)],deco:'yurts'}};
const BASE=[.74,.79,.845,.90,1.0],DEPTH=[.05,.12,.26,.55,1];

const CAMEL=new Path2D('M92 298C92 262 100 238 112 216C125 191 142 177 163 177C189 177 201 203 212 222C223 203 235 177 261 177C290 177 303 208 313 238C319 256 328 268 341 268C357 268 362 250 362 226L362 166C362 139 380 122 405 122L424 122C449 122 465 137 465 158C465 179 450 192 430 192L427 192C421 192 418 195 418 201L418 262C418 332 387 374 330 374L170 374C120 372 92 340 92 298Z M372 132C366 116 368 104 374 98C386 102 394 112 396 126Z');
const RUG=new Path2D('M170 180C196 180 202 206 212 222C221 206 230 184 248 178L272 330C240 342 190 342 156 330Z');
/// `step` is the phase of the walk, `hop` how high the camel is off the ground.
function camel(x,cx,cy,w,step,body,rug,{hop=0,load=false,chew=0}={}){
 const k=w/373;x.save();x.translate(cx,cy-hop);x.scale(k,k);x.translate(-275,-452);
 x.strokeStyle=body;x.lineCap='round';x.lineWidth=31;
 for(const[hx,p]of[[142,0],[184,Math.PI],[316,Math.PI*.5],[356,Math.PI*1.5]]){const a=Math.sin(step+p),l=Math.max(0,Math.cos(step+p));x.beginPath();x.moveTo(hx,340);x.lineTo(hx+a*12,390);x.lineTo(hx+a*30,438-l*18*(step?1:0));x.stroke()}
 x.translate(0,Math.sin(step*2)*5);x.fillStyle=body;x.fill(CAMEL);
 if(rug){x.fillStyle=rug;x.fill(RUG)}
 if(load){x.fillStyle='#e9a24b';x.beginPath();x.roundRect(150,64,128,118,16);x.fill();x.fillStyle='#fff4df';x.fillRect(204,64,20,118)}
 x.fillStyle='#1c1230';x.beginPath();x.arc(414,150,11,0,7);x.fill();
 if(chew){x.strokeStyle='#1c1230';x.lineWidth=9;x.beginPath();x.moveTo(436,172+chew*3);x.lineTo(460,170+chew*3);x.stroke()}
 x.restore()}

const ground=(c,i,h)=>{const g=mix(hex(c.far),hex(c.near),i/4).map((v,k)=>v*h.light[k]);return mix(g,hex(h.haze),[.62,.42,.22,.07,0][i])};
class Scene{
 constructor(canvas){this.c=canvas;this.x=canvas.getContext('2d');this.cam=2;this.a=this.b='dunes';this.t=1;this.ha=this.hb='evening';this.ht=1;this.speed=1;this.trot=0;this.drops=[]}
 size(){const d=Math.min(devicePixelRatio||1,2),r=this.c.getBoundingClientRect();this.W=r.width;this.H=r.height;if(this.c.width!==Math.round(r.width*d)||this.c.height!==Math.round(r.height*d)){this.c.width=Math.round(r.width*d);this.c.height=Math.round(r.height*d)}this.x.setTransform(d,0,0,d,0,0)}
 go(place,dir=1){if(place===this.b)return;this.a=this.t<.5?this.a:this.b;this.b=place;this.t=0;this.dir=dir;this.trot=1}
 hour(h){if(h===this.hb)return;this.ha=this.hb;this.hb=h;this.ht=0}
 height(i,px){const u=(px/this.H)+this.cam*DEPTH[i]*1.2,A=PLACES[this.a],B=PLACES[this.b],t=this.e;return this.H*(BASE[i]-lerp(A.f[i](u)*A.amp[i],B.f[i](u)*B.amp[i],t))}
 color(i){const f=p=>{const g=ground(PLACES[p],i,HOURS[this.ha]),h=ground(PLACES[p],i,HOURS[this.hb]);return mix(g,h,this.ht)};return mix(f(this.a),f(this.b),this.e)}
 sky(k){return mix(hex(HOURS[this.ha].sky[k]),hex(HOURS[this.hb].sky[k]),this.ht)}
 frame(dt,now,caravan,weather,road){
  this.size();const{x,W,H}=this;if(!(W>0&&H>0))return;this.t=Math.min(1,this.t+dt/1.25);this.ht=Math.min(1,this.ht+dt/1.1);
  this.e=this.t<.5?4*this.t**3:1-(-2*this.t+2)**3/2;
  const rush=this.t<1?Math.sin(this.t*Math.PI)*2.6*(this.dir||1):0;this.cam+=dt*(.022*this.speed+rush*.55);
  let g=x.createLinearGradient(0,0,0,H*.86);[0,.38,.74,1].forEach((p,k)=>g.addColorStop(p,css(this.sky(k))));x.fillStyle=g;x.fillRect(0,0,W,H);
  const st=lerp(HOURS[this.ha].stars,HOURS[this.hb].stars,this.ht);if(st>.02)for(let i=0;i<110;i++){const q=hash(5,i),y=hash(6,i)**1.6*H*.6,tw=.55+.45*Math.sin(now*(.6+hash(7,i))+i);x.fillStyle=`rgba(255,250,235,${st*tw*(.25+.7*hash(8,i))})`;const r=.5+hash(9,i)*1.1;x.beginPath();x.arc(q*W,y,r,0,7);x.fill()}
  const sa=HOURS[this.ha].sun,sb=HOURS[this.hb].sun,s=[0,1,2].map(k=>lerp(sa[k],sb[k],ease(this.ht))),core=mix(hex(sa[3]),hex(sb[3]),this.ht),halo=mix(hex(sa[4]),hex(sb[4]),this.ht),SX=Math.max(s[0]*W,60),SY=s[1]*H,SR=s[2]*Math.min(H,900);
  for(const[k,a]of[[7,.10],[4,.13],[2.2,.2]]){g=x.createRadialGradient(SX,SY,SR*.6,SX,SY,SR*k);g.addColorStop(0,css(halo,a));g.addColorStop(1,css(halo,0));x.fillStyle=g;x.fillRect(0,0,W,H)}
  x.fillStyle=css(core);x.beginPath();x.arc(SX,SY,SR,0,7);x.fill();
  for(let i=0;i<5;i++){if(i===4&&caravan)this.walk(now,caravan,road);this.layer(i,now)}
  if(weather)this.fall(dt,now,weather)}
 layer(i,now){const{x,W,H}=this,c=this.color(i);x.beginPath();x.moveTo(-2,H+2);for(let px=-2;px<=W+4;px+=3)x.lineTo(px,this.height(i,px));x.lineTo(W+4,H+2);x.closePath();x.fillStyle=css(c);
  x.save();x.fill();x.clip();for(const[p,a]of[[this.a,1-this.e],[this.b,this.e]])if(a>.02){x.globalAlpha=a;this.deco(PLACES[p].deco,i,c,now)}x.restore();
  for(const[p,a]of[[this.a,1-this.e*2],[this.b,this.e*2-1]])if(a>.02){x.globalAlpha=a;this.stand(PLACES[p].deco,i,c,now);x.globalAlpha=1}}
 // What lies on the ground and is cut off by its edge.
 deco(kind,i,c,now){const{x,W,H}=this,off=this.cam*DEPTH[i]*1.2,ink=mix(c,[20,10,40],.22),lit=mix(c,[255,246,226],.2);
  if(kind==='dune'){const s=[1,2,3,4,5][i],w=[.62,.8,.95,1.25,1.5][i];const from=Math.floor(off/w+s)-1,to=Math.ceil((W/H+off)/w+s)+1;for(let k=from;k<to;k++){const at=p=>((k+p-s)*w-off)*H,X=at(.62),Y=this.height(i,X);x.beginPath();x.moveTo(X,Y-1);for(let p=.62;p<=1.001;p+=.02)x.lineTo(at(p),this.height(i,at(p))-1);x.bezierCurveTo(at(.93),H*BASE[i]+H*.05,at(.66),H*BASE[i]+H*.03,at(.5),H*BASE[i]+H*.13);x.bezierCurveTo(at(.62),H*BASE[i]-H*.0,at(.52),Y+H*.045,X,Y-1);x.fillStyle=css(ink);x.fill()}}
  if(kind==='snow'&&i<2||kind==='yurts'&&i===0){const s=kind==='snow'?[2,5][i]:9,w=kind==='snow'?[.19,.24][i]:.26;const from=Math.floor(off/w+s)-1,to=Math.ceil((W/H+off)/w+s)+2;for(let k=from;k<to;k++){if(k&1)continue;const at=p=>((k+p-s)*w-off)*H,X=at(0),Y=this.height(i,X);x.beginPath();x.moveTo(X,Y);for(let p=0;p<=1.01;p+=.1)x.lineTo(at(p),this.height(i,at(p)));x.lineTo(at(1),H);x.lineTo(at(-.25),H);x.lineTo(at(.12),lerp(Y,H*BASE[i],.55));x.lineTo(at(-.06),lerp(Y,H*BASE[i],.32));x.fillStyle=css(ink,.75);x.fill();
    const y=p=>this.height(i,at(p));x.beginPath();x.moveTo(X,Y-2);x.lineTo(at(.34),y(.34));x.lineTo(at(.2),y(.34)-H*.012);x.lineTo(at(.1),y(.34)+H*.012);x.lineTo(at(-.02),y(.3)-H*.01);x.lineTo(at(-.14),y(-.3)+H*.01);x.lineTo(at(-.32),y(-.32));x.fillStyle=css(mix(c,[255,252,246],.62),.9);x.fill()}}
  if(kind==='sea'&&i>=1&&i<3){for(let k=0;k<26;k++){const q=hash(31+i,k),y=H*(BASE[1]+.004+(BASE[3]-.05-BASE[1])*((k+.5)/26)),l=W*(.03+.09*hash(41,k))*(0.6+k/26),X=((q*1.3+now*.006*(hash(4,k)-.5))%1.2-.1)*W;x.fillStyle=css(lit,.35+.25*Math.sin(now*1.2+k));x.fillRect(X,y,l,1.6)}}}
 // What stands on it.
 stand(kind,i,c,now){const{x,W,H}=this,off=this.cam*DEPTH[i]*1.2;
  const each=(w,s,f)=>{for(let k=Math.floor(off/w)-1;k<(W/H+off)/w+1;k++){const r=hash(s,k),X=((k+.2+.6*r)*w-off)*H;f(X,this.height(i,X),r,k)}};
  if(kind==='firs'||kind==='snow'&&i===2){const T=kind==='snow'?.03:[0,.022,.04,0,.12][i];if(T)each(T*.55,17+i,(X,Y,r,k)=>{if(i===4&&hash(3,k)<.55)return;const h=T*H*(.6+.7*hash(19,k)),w=h*.42;x.fillStyle=css(mix(c,[8,14,30],.12));x.beginPath();for(let f=0;f<4;f++){const y=Y+h*.1-h*f*.21,ww=w*(1-f*.21);x.moveTo(X-ww/2,y);x.lineTo(X,y-h*.38);x.lineTo(X+ww/2,y)}x.fill()})}
  if(kind==='yurts'&&i===2)each(.42,51,(X,Y,r)=>{const s=H*.032;Y+=s*.1;x.fillStyle=css(mix(this.color(4),[255,248,235],.72));x.beginPath();x.moveTo(X-s,Y);x.lineTo(X-s*.95,Y-s*.62);x.quadraticCurveTo(X-s*.4,Y-s*1.2,X,Y-s*1.25);x.quadraticCurveTo(X+s*.4,Y-s*1.2,X+s*.95,Y-s*.62);x.lineTo(X+s,Y);x.fill();x.fillStyle='#c5402f';x.fillRect(X-s*.95,Y-s*.68,s*1.9,s*.13);x.fillRect(X-s*.2,Y-s*.5,s*.4,s*.5);for(let p=0;p<4;p++){const q=(now*.12+p/4+r)%1;x.fillStyle=`rgba(255,250,240,${.28*(1-q)})`;x.beginPath();x.arc(X+Math.sin(q*5+r*9)*s*.3+q*s*.8,Y-s*1.3-q*s*2.4,s*(.12+.28*q),0,7);x.fill()}});
  if(kind==='dune'&&i===2)each(1.7,61,(X,Y,r)=>{const s=H*.05;x.strokeStyle=css(mix(c,[24,40,30],.7));x.lineWidth=s*.09;x.lineCap='round';x.beginPath();x.moveTo(X,Y+2);x.quadraticCurveTo(X+s*.1,Y-s*.6,X+s*.28,Y-s);x.stroke();for(let l=0;l<6;l++){const a=-2.9+l*.52+Math.sin(now*.7+l)*.05;x.beginPath();x.moveTo(X+s*.28,Y-s);x.quadraticCurveTo(X+s*.28+Math.cos(a)*s*.4,Y-s+Math.sin(a)*s*.5,X+s*.28+Math.cos(a)*s*.62,Y-s+Math.sin(a)*s*.2+s*.16);x.stroke()}});
  if(kind==='sea'&&i===2)each(1.1,71,(X,Y,r)=>{const s=H*.03;Y+=Math.sin(now*.9+r*9)*1.5-H*.012;X+=Math.sin(now*.05+r)*20;x.fillStyle='rgba(255,250,240,.92)';x.beginPath();x.moveTo(X,Y-s*1.5);x.quadraticCurveTo(X+s*.9,Y-s*.7,X+s*.8,Y-s*.2);x.lineTo(X,Y-s*.2);x.fill();x.fillStyle='#c5402f';x.beginPath();x.moveTo(X-s*.6,Y-s*.1);x.lineTo(X+s*.95,Y-s*.1);x.lineTo(X+s*.6,Y+s*.22);x.lineTo(X-s*.4,Y+s*.22);x.fill()})}
 walk(now,who,road){const{x,H}=this,r=road||{left:0,width:this.W},n=who.length,w=Math.min(34,(r.width-8)/n*1.02),gap=(r.width-10)/n,trot=this.t<1?1+Math.abs(Math.sin(this.t*Math.PI))*2.2:1;
  who.forEach((p,k)=>{const cx=r.left+5+gap*(n-k-.5)+p.dx,y=this.height(3,cx)+3+w*.02;p.step=(p.step||k*1.7)+p.dt*5.2*trot*this.speed;camel(x,cx,y,w*(p.size||1),this.speed?p.step:0,css(mix(mix([255,243,222],hex(HOURS[this.hb].haze),.12).map((v,i)=>v*Math.max(HOURS[this.hb].light[i],.55)),[0,0,0],0)),p.rug,{hop:Math.max(0,p.hop||0),chew:p.chew});p.x=cx;p.y=y-w;p.w=w})}
 fall(dt,now,kind){const{x,W,H}=this,want={snow:Math.min(170,W/7),rain:Math.min(150,W/8),fireflies:26,petals:26,embers:40}[kind]||0;if(this.kind!==kind){this.kind=kind;this.drops=[]}
  while(this.drops.length<want)this.drops.push({x:Math.random(),y:Math.random(),z:Math.random(),p:Math.random()*7});
  for(const d of this.drops){const z=.35+.65*d.z;
   if(kind==='snow'){d.y+=dt*.045*z*(900/H)**.5;d.x+=Math.sin(now*.6+d.p)*dt*.008+dt*.006;x.fillStyle=`rgba(255,255,255,${.35+.55*z})`;x.beginPath();x.arc(d.x*W,d.y*H,.8+2.1*z*z,0,7);x.fill()}
   if(kind==='rain'){d.y+=dt*1.25*z;d.x-=dt*.05*z;x.strokeStyle=`rgba(205,226,255,${.16+.3*z})`;x.lineWidth=1;x.beginPath();x.moveTo(d.x*W,d.y*H);x.lineTo(d.x*W+2.4*z,d.y*H-15*z);x.stroke()}
   if(kind==='fireflies'){const a=Math.max(0,Math.sin(now*1.1*z+d.p))**2,X=(d.x+Math.sin(now*.13*z+d.p)*.03)*W,Y=(.5+.46*((d.y+Math.sin(now*.2+d.p)*.04)%1))*H;for(const[r,k]of[[9,.12],[4,.28],[1.7,1]]){x.fillStyle=`rgba(255,232,140,${a*k})`;x.beginPath();x.arc(X,Y,r*z,0,7);x.fill()}}
   if(kind==='petals'){d.y+=dt*.05*z;d.x+=dt*(.02+.015*Math.sin(now+d.p));x.save();x.translate(d.x*W,d.y*H);x.rotate(now*z+d.p);x.fillStyle=`rgba(255,${178+30*z|0},205,${.55+.4*z})`;x.beginPath();x.ellipse(0,0,5.5*z,2.8*z*(.4+.6*Math.abs(Math.sin(now*1.3+d.p))),0,0,7);x.fill();x.restore()}
   if(kind==='embers'){d.y-=dt*.06*z;d.x+=Math.sin(now*1.4+d.p)*dt*.012;x.fillStyle=`rgba(255,${140+70*z|0},70,${Math.max(0,d.y)*.95*(.6+.4*Math.sin(now*5+d.p))})`;x.beginPath();x.arc(d.x*W,d.y*H,.7+1.3*z,0,7);x.fill();if(d.y<.35)d.y=1.05}
   if(d.y>1.03&&kind!=='embers'){d.y=-.03;d.x=Math.random()}if(d.x>1.03)d.x=-.03;if(d.x<-.05)d.x=1.02}}}
const lerp=(a,b,t)=>a+(b-a)*t,ease=t=>t*t*(3-2*t);
