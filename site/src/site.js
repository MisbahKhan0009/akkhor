/* Navigation, small controls and the live engine. */
{
const $=(s,r=document)=>r.querySelector(s),$$=(s,r=document)=>[...r.querySelectorAll(s)];
const calm=matchMedia('(prefers-reduced-motion:reduce)').matches;
const base=document.body.dataset.single!==undefined;

/* One file holds every page when the site is shown as an artifact: the hash picks the page. */
if(base){
  const pages=$$('[data-page]');
  const go=first=>{
    let id='';try{id=decodeURIComponent(location.hash.slice(1))}catch{}
    if(id==='main'&&!first){const h=$('[data-page]:not([hidden]) h1');h.tabIndex=-1;h.focus();return}
    const el=id?document.getElementById(id):null;
    const p=el?.closest('[data-page]')||pages.find(x=>x.dataset.page===id)||pages[0];
    const changed=p.hidden||first;
    pages.forEach(x=>x.hidden=x!==p);
    document.title=p.dataset.title;
    $$('.top nav a').forEach(a=>a.getAttribute('href')==='#'+p.dataset.page?a.setAttribute('aria-current','page'):a.removeAttribute('aria-current'));
    if(el&&el!==p)el.scrollIntoView();else if(changed&&!first){scrollTo(0,0);const h=$('h1',p);h.tabIndex=-1;h.focus({preventScroll:true})}
  };
  addEventListener('hashchange',()=>go(false));go(true);
}
const burger=$('.burger'),nav=$('.top nav');
const menu=o=>{nav.classList.toggle('open',o);burger.setAttribute('aria-expanded',o);burger.textContent=o?'Close':'Menu'};
burger.onclick=()=>menu(!nav.classList.contains('open'));
nav.addEventListener('click',e=>e.target.closest('a')&&menu(false));
addEventListener('keydown',e=>{if(e.key==='Escape'&&nav.classList.contains('open')){menu(false);burger.focus()}});

/* Conjunct on the first screen */
const conj=$('#conj');
if(conj){
  const st=$('.stage',conj),[a,b,c,w]=st.children,eq=$('.eq',conj);let t=[];
  /* every conjunct has its own width and depth: measure the ink and fit it to the stage */
  const ctx=document.createElement('canvas').getContext('2d');
  const fit=()=>{
    const s=w.dataset.t,f=st.lang==='hi'?'Anek Devanagari':'Anek Bangla',W=st.clientWidth,H=st.clientHeight;if(!s||!W)return;
    if('lang'in ctx)ctx.lang=st.lang;ctx.font='700 200px "'+f+'"';const m=ctx.measureText(s),l=m.actualBoundingBoxLeft,r=m.actualBoundingBoxRight,u=m.actualBoundingBoxAscent,d=m.actualBoundingBoxDescent;
    const px=200*Math.min(W*.92/(l+r),H*.82/(u+d));
    w.style.fontFamily='"'+f+'"';w.style.fontSize=px+'px';
    w.style.translate=((m.width-r+l)/2/200*px)+'px '+(((u-d)-(m.fontBoundingBoxAscent-m.fontBoundingBoxDescent))/2/200*px)+'px';
  };
  new ResizeObserver(fit).observe(st);
  const show=(letters,whole,move)=>{
    t.forEach(clearTimeout);t=[];
    const hi=/[\u0900-\u097f]/.test(whole)?'hi':'bn';
    [a,b,c].forEach((e,i)=>e.textContent=letters[i]||'');w.dataset.t=whole;st.lang=hi;
    eq.innerHTML=letters.map((l,i)=>(i?i===letters.length-1?' and ':', ':'')+'<b lang="'+hi+'">'+l+'</b>').join('')+' are drawn as one shape: <b lang="'+hi+'">'+whole+'</b>';
    st.classList.toggle('three',letters.length>2);fit();document.fonts?.load('700 20px "'+(hi==='hi'?'Anek Devanagari':'Anek Bangla')+'"',whole).then(fit,()=>{});
    if(!move||calm){st.classList.remove('far','meet');return}
    /* apart, then printed over each other, then the shape they make */
    const spans=$$('span',st);spans.forEach(e=>e.style.transition='none');st.classList.remove('meet');st.classList.add('far');st.offsetWidth;spans.forEach(e=>e.style.transition='');
    t.push(setTimeout(()=>{st.classList.remove('far');st.classList.add('meet')},450),setTimeout(()=>st.classList.remove('meet'),1650));
  };
  $$('.picks button',conj).forEach(x=>x.onclick=()=>{$$('.picks button',conj).forEach(y=>y.setAttribute('aria-pressed',y===x));show(x.dataset.l.split(' '),x.textContent,true)});
  (document.fonts?.ready||Promise.resolve()).then(()=>show(['ক','ষ'],'ক্ষ',true));
}

/* Tabs, reel, copy buttons */
$$('[role=tablist]').forEach(l=>{const ts=$$('[role=tab]',l);const pick=x=>{ts.forEach(y=>{const on=y===x;y.setAttribute('aria-selected',on);y.tabIndex=on?0:-1;document.getElementById(y.getAttribute('aria-controls')).hidden=!on})};
  ts.forEach((x,i)=>{x.onclick=()=>pick(x);x.onkeydown=e=>{const d={ArrowRight:1,ArrowLeft:-1}[e.key];if(d){const n=ts[(i+d+ts.length)%ts.length];pick(n);n.focus()}}})});
$$('[data-reel]').forEach(x=>x.onclick=()=>{const r=$('#reel');r.scrollBy({left:x.dataset.reel*r.clientWidth*.7,behavior:calm?'auto':'smooth'})});
$$('.cp').forEach(x=>x.onclick=async()=>{try{await navigator.clipboard.writeText(x.parentNode.querySelector('pre').textContent);x.textContent='Copied'}catch{getSelection().selectAllChildren(x.parentNode.querySelector('pre'));x.textContent='Selected'}setTimeout(()=>x.textContent='Copy',1800)});

/* The engine */
const SIZE=+document.body.dataset.wasm,enc=new TextEncoder,dec=new TextDecoder;
let mod,loading;
const load=say=>loading??=(async()=>{
  const r=await fetch('assets/akkhor.wasm');if(!r.ok)throw Error('engine '+r.status);
  const parts=[];let n=0;const rd=r.body.getReader();
  for(;;){const{done,value}=await rd.read();if(done)break;parts.push(value);n+=value.length;load.say?.('Loading the engine: '+(n/1e6).toFixed(1)+' of '+(SIZE/1e6).toFixed(1)+' MB')}
  mod=await WebAssembly.compile(await new Blob(parts).arrayBuffer());return mod;
})().catch(e=>{loading=null;throw e});
class Engine{
  static async make(){await load();const e=new Engine;e.x=(await WebAssembly.instantiate(mod,{})).exports;return e}
  put(...b){const n=b.reduce((a,c)=>a+c.length,0),p=this.x.input(n),u=new Uint8Array(this.x.memory.buffer,p,n);let o=0;for(const c of b){u.set(c,o);o+=c.length}}
  out(){return dec.decode(new Uint8Array(this.x.memory.buffer,this.x.out_ptr(),this.x.out_len()))}
  ask(f,text){this.put(enc.encode(text));this.x[f]();return this.out()}
}
/* Loads something when it is close to the screen, or at once when it is used. */
const near=(el,f)=>{const o=new IntersectionObserver(es=>{if(es.some(e=>e.isIntersecting)){o.disconnect();f()}},{rootMargin:'300px'});o.observe(el)};

const demo=$('#demo');
if(demo){
  const cv=$('#cv'),g=cv.getContext('2d'),stat=$('#stat'),where=$('#where'),view=$('#view'),q=$('#demo-q'),syl=$('#syl'),chars=$('#chars'),note=$('#sylnote'),found=$('#found');
  const st={f:'bangla-no-text-layer.pdf',mode:'reflow',unit:0,screen:0,theme:0,size:21};
  let en,info,img,tapped=null,marks=[],busy=false,queue=null,screens=1,bytes=null;
  const say=t=>stat.textContent=t;load.say=say;
  const dark=()=>st.theme>1;
  const pdf=()=>info?.info.format==='pdf',canReflow=()=>pdf()&&info.info.reflowable&&info.chapters>0;
  const reflowing=()=>canReflow()&&st.mode==='reflow';
  const units=()=>reflowing()?info.chapters:info.units;
  const run=async f=>{if(busy){queue=f;return}busy=true;try{await f()}catch(e){console.error(e);en=null;say(e instanceof WebAssembly.RuntimeError?'The engine stopped on this file. Pick a book to start it again.':'That did not work: '+e.message)}busy=false;if(queue){const n=queue;queue=null;run(n)}};
  const openBook=async(name,data)=>{
    say('Opening '+name);en=await Engine.make();const n=enc.encode(name),t=performance.now();en.put(n,data);const ok=en.x.open(n.length),r=JSON.parse(en.out()),ms=performance.now()-t;
    if(!ok){info=null;blank();say(name+' could not be opened: '+r.error+'.');return false}
    info=r;st.unit=st.screen=0;tapped=null;info.ms=ms;return true;
  };
  const draw=()=>{
    if(!en||!info)return;
    const w=view.clientWidth,dpr=Math.min(devicePixelRatio||1,2),W=Math.round(w*dpr),H=Math.round(w*4/3*dpr),t=performance.now();
    if(!en.x.page(st.unit,st.screen,W,H,st.theme,Math.round(st.size*dpr),reflowing()?1:0)){say('This page could not be drawn: '+JSON.parse(en.out()).error+'.');return}
    const o=JSON.parse(en.out()),ms=performance.now()-t;
    img=new ImageData(new Uint8ClampedArray(en.x.memory.buffer.slice(en.x.pix_ptr(),en.x.pix_ptr()+o.w*o.h*4)),o.w,o.h);
    screens=o.screens;if(o.screen!==undefined)st.screen=o.screen;
    cv.width=o.w;cv.height=o.h;cv.style.width=o.w/dpr+'px';cv.hidden=false;$('#poster')?.remove();
    view.style.background=['#f7f3ea','#f1e4cc','#2a2825','#000'][st.theme];
    const unit=pdf()&&!reflowing()||info.info.format==='cbz'?'Page':'Chapter';
    where.textContent=unit+' '+(st.unit+1)+' of '+units()+(screens>1?', screen '+(st.screen+1)+' of '+screens:'');
    $('#prev').disabled=!st.unit&&!st.screen;$('#next').disabled=st.unit>=units()-1&&st.screen>=screens-1;
    $('#viewseg').hidden=!canReflow();$('#sizes').hidden=info.info.format==='cbz'||pdf()&&!reflowing();
    $$('#viewseg button').forEach(b=>b.setAttribute('aria-pressed',b.dataset.v===st.mode));
    en.x.text();const text=en.out();$('#copy').textContent=text||'This page has no text.';$('#copy').lang=info.info.language||'';
    cv.setAttribute('aria-label',text?'Page drawn by Akkhor: '+text.slice(0,140):'Page drawn by Akkhor');
    say('Drawn in '+ms.toFixed(ms<10?1:0)+' ms by the engine in your browser'+(info.info.title?'. '+info.info.title:''));
    search();
  };
  const paint=()=>{
    if(!img)return;g.putImageData(img,0,0);
    g.save();g.globalCompositeOperation=dark()?'screen':'multiply';
    g.fillStyle=dark()?'#7a5c00':'#ffd45c';for(const[x,y,w,h]of marks)g.fillRect(x,y+h*.1,w,h*.8);
    if(tapped){g.fillStyle=dark()?'#8a0f3e':'#ffa9c5';for(const[x,y,w,h]of tapped)g.fillRect(x-2,y+h*.05,w+4,h*.9)}
    g.restore();
    if(tapped){g.strokeStyle=dark()?'#ff79a6':'#cf1259';g.lineWidth=2.5;for(const[x,y,w,h]of tapped)g.strokeRect(x-2,y+h*.05,w+4,h*.9)}
  };
  const search=()=>{
    const s=q.value.trim();marks=[];if(!en||!info)return;
    if(s){const r=JSON.parse(en.ask('find',s));marks=r.boxes;const onPage=pdf()&&!reflowing(),place=onPage?'on this page':'in this chapter';$('#demo-ql').textContent=onPage?'Search this page':'Search this chapter';
      found.textContent=info.info.format==='cbz'?'A comic page has no text to search.':r.count===0?'No match '+place+'.':r.count+(r.count===1?' match ':' matches ')+place+(r.screens.length>1?', on screens '+r.screens.slice(0,6).map(x=>x+1).join(', ')+(r.screens.length>6?' and more':''):'')+'.'+(s==='ক'?' The ক inside ক্ষ is not counted.':'')}
    else found.textContent='Type a word or a letter.';
    paint();
  };
  const tell=t=>{
    syl.textContent=t;syl.lang=chars.lang=/[\u0900-\u097f]/.test(t)?'hi':/[\u0980-\u09ff]/.test(t)?'bn':'en';const cs=[...t];
    chars.replaceChildren(...cs.map(c=>{const s=document.createElement('span');s.textContent=/\p{M}/u.test(c)?'◌'+c:c==='\u200d'||c==='\u200c'?'·':c;const m=document.createElement('small');m.textContent='U+'+c.codePointAt(0).toString(16).toUpperCase().padStart(4,'0');s.append(m);return s}));
    note.textContent=cs.length>1?'One unit on the page, '+cs.length+' characters in the text. It is selected, found and moved to the next line as one.':'One letter, one character.';
  };
  const tap=(x,y)=>{if(!en?.x.tap(x,y))return false;const r=JSON.parse(en.out());tapped=r.boxes;tell(r.text);paint();return true};
  cv.onclick=e=>{const r=cv.getBoundingClientRect();tap((e.clientX-r.left)*cv.width/r.width,(e.clientY-r.top)*cv.height/r.height)};
  const firstTap=()=>{for(const s of['ক্ষ','ন্ত','ক্ত','क्ष','त्र','न्द']){const r=JSON.parse(en.ask('find',s));const b=r.boxes.find(b=>b[2]<b[3]*3);if(b&&tap(b[0]+b[2]/2,b[1]+b[3]/2))return}
    for(let y=.06;y<.9;y+=.02)for(let x=.1;x<.9;x+=.05)if(tap(cv.width*x,cv.height*y))return};
  const blank=()=>{syl.textContent='';chars.replaceChildren();note.textContent=info?.info.format==='cbz'?'Comic pages are pictures, so there are no letters to tap.':'Tap any letter on the page.'};
  const show=(name,data)=>run(async()=>{if(await openBook(name,data)){draw();blank();firstTap()}});
  const sample=(f,v)=>run(async()=>{st.f=f;st.mode=v||'reflow';const r=await fetch('assets/books/'+f+(base?'.json':''));if(!r.ok)throw Error('the book did not load');bytes=base?Uint8Array.from(atob(await r.json()),c=>c.charCodeAt(0)):new Uint8Array(await r.arrayBuffer());if(await openBook(f,bytes)){if(info.info.language==='hi'&&q.value==='ক')q.value='क';else if(info.info.language==='bn'&&q.value==='क')q.value='ক';draw();blank();firstTap()}});
  $$('.books button',demo).forEach(b=>b.onclick=()=>{$$('.books button',demo).forEach(x=>x.setAttribute('aria-pressed',x===b));sample(b.dataset.f,b.dataset.v)});
  const own=f=>{if(!f)return;if(f.size>80e6){say('That file is over 80 MB, too large for this demo.');return}$$('.books button',demo).forEach(x=>x.setAttribute('aria-pressed',false));st.mode='page';f.arrayBuffer().then(b=>show(f.name,new Uint8Array(b)))};
  $('#own-file').onchange=e=>{own(e.target.files[0]);e.target.value=''};
  const drop=$('#drop');for(const el of[drop,view]){el.addEventListener('dragover',e=>{e.preventDefault();drop.classList.add('over')});el.addEventListener('dragleave',()=>drop.classList.remove('over'));el.addEventListener('drop',e=>{e.preventDefault();drop.classList.remove('over');own(e.dataTransfer.files[0])})}
  const again=()=>run(async()=>{tapped=null;blank();draw()});
  $$('#viewseg button').forEach(b=>b.onclick=()=>{st.mode=b.dataset.v;st.unit=st.screen=0;again()});
  $$('.sw button',demo).forEach(b=>b.onclick=()=>{$$('.sw button',demo).forEach(x=>x.setAttribute('aria-pressed',x===b));st.theme=+b.dataset.t;run(async()=>draw())});
  $$('#sizes button').forEach(b=>b.onclick=()=>{st.size=Math.max(14,Math.min(38,st.size+3*b.dataset.s));again()});
  const turn=d=>run(async()=>{if(d>0){if(st.screen<screens-1)st.screen++;else if(st.unit<units()-1){st.unit++;st.screen=0}else return}else if(st.screen>0)st.screen--;else if(st.unit>0){st.unit--;st.screen=1e6}else return;tapped=null;blank();draw()});
  $('#next').onclick=()=>turn(1);$('#prev').onclick=()=>turn(-1);
  q.oninput=()=>run(async()=>search());
  let lastW=0;const fit=new ResizeObserver(()=>{const w=view.clientWidth;if(info&&w&&Math.abs(w-lastW)>8){lastW=w;again()}});fit.observe(view);
  near(demo,()=>{lastW=view.clientWidth;sample(st.f)});
}

const sin=$('#split-in');
if(sin){
  let en;const bin=$('#bijoy-in'),out=$('#split-out');load.say??=t=>$('#trystat').textContent=t;
  const cut=()=>{if(en)out.replaceChildren(...JSON.parse(en.ask('split',sin.value)).map(s=>{const e=document.createElement('span');e.textContent=s;if(!s.trim())e.className='sp';return e}))};
  const conv=()=>{if(en)$('#bijoy-out').textContent=en.ask('bijoy',bin.value)};
  near(sin,()=>Engine.make().then(e=>{en=e;$('#trystat').textContent='Done by the engine in your browser as you type.';cut();conv();sin.oninput=cut;bin.oninput=conv}).catch(()=>$('#trystat').textContent='The engine did not load, so these two examples cannot change.'));
}
}
