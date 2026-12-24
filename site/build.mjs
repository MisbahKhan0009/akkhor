// Builds the site twice from src/: `dist/` for any web host (one HTML file a page)
// and `artifact/` (one HTML file, pages picked by the hash).  node build.mjs
import fs from 'node:fs';
const read=f=>fs.readFileSync(new URL(f,import.meta.url),'utf8');
const order=['home','engine','reader','results','docs','about'];
const labels={engine:'Engine',reader:'Reader app',results:'Results',docs:'Docs',about:'About'};
const DATE='24 December 2026';

/* ---------- numbers, all from docs/case-study/data in the engine repository ---------- */
const bars=(rows,{max,fmt=v=>v,cap}={})=>{const m=max??Math.max(...rows.map(r=>r[1]));return `<dl class="bars">${rows.map(([n,v])=>`<div${n.startsWith('Akkhor')?' class="me"':''}><dt>${n}</dt><dd><i style="--v:${(v/m).toFixed(4)}"></i>${fmt(v)}</dd></div>`).join('')}</dl>${cap?`<p class="small">${cap}</p>`:''}`};
const fig=(t,p,b)=>`<div class="fig"><h3>${t}</h3>${p?`<p class="small">${p}</p>`:''}${b}</div>`;
const pc=v=>v+'%',ms=v=>v+' ms';
const E=(a,b,c,d)=>[['Akkhor',a],['MuPDF',b],['PDFium',c],['Poppler',d]];
const charts={
 cold:fig('Page 2,000 from a cold start','Milliseconds, empty disk cache. Poppler was not measured here.',bars([['Akkhor',12.5],['PDFium',141],['MuPDF',225]],{fmt:ms})),
 cer:[
  fig('PDFs as programs save them','Everyone does well here.',bars(E(0,.5,.6,0),{max:100,fmt:pc})),
  fig('Bangla typed in Bijoy','An old encoding, still common.',bars(E(0,96.5,96.4,96.4),{max:100,fmt:pc})),
  fig('No letters stored, font known','Only shapes are left in the file. Akkhor has a full copy of the font.',bars(E(0,99.8,99.7,99.7),{max:100,fmt:pc})),
  fig('No letters stored, built-in fonts only','Akkhor without the phone\'s fonts: right for Noto, wrong for fonts it has never seen.',bars(E(41,99.8,99.7,99.7),{max:100,fmt:pc})),
 ].join(''),
 words:[
  fig('Words found by a search','16 PDFs saved by Chrome and LibreOffice.',bars(E(100,96.6,86.4,97.1),{max:100,fmt:pc})),
  fig('A real Bangla book','200 pages, made in Word and passed through Acrobat. Akkhor is measured with the book\'s two free fonts and is also the reference, checked by eye on three pages.',bars([['Akkhor',100],['Akkhor, built-in fonts',68.2],['MuPDF',26.1],['PDFium',25.9],['Poppler',25.7]],{max:100,fmt:pc})),
  fig('Books set in XeLaTeX','Six PDFs. The spaces are not stored, so they have to be measured.',bars(E(99.9,5.4,55.7,53.7),{max:100,fmt:pc})),
  fig('Books saved by Word','Six PDFs, through LibreOffice.',bars(E(100,97.8,93.4,96),{max:100,fmt:pc})),
 ].join(''),
 speed:[
  fig('Last page, first draw','File already in memory, normal size.',bars(E(2.7,12.8,15.8,23.9),{fmt:ms})),
  fig('File opening','File already in memory.',bars(E(.21,.5,.97,1.7),{fmt:ms})),
  fig('File opening and last page, cold disk','Poppler was not measured here.',bars([['Akkhor',12.5],['PDFium',141],['MuPDF',225]],{fmt:ms})),
  fig('Last page, second draw','MuPDF and PDFium are faster here.',bars(E(2,1.2,1.4,18.4).slice(0,3),{fmt:ms})),
 ].join(''),
 files:[
  fig('Damaged PDFs that still show page 1','Out of 200, the same files for everyone. No engine crashed or hung.',bars(E(145,130,109,117),{max:200})),
  fig('Table rows read in order','Eight PDFs with tables. The others have no reflow, so their page text is used.',bars(E(100,65,76,48),{max:100,fmt:pc})),
  fig('Library size on Linux','Megabytes, stripped. They do different things: Akkhor here has PDF, EPUB, text and Indic shaping; PDFium and Poppler read PDF only, and Poppler needs other libraries; MuPDF includes many formats and fonts.',bars(E(5.8,36.3,6.7,3.6),{fmt:v=>v+' MB'})),
  fig('Library size on Android','Akkhor for arm64. The last three formats add 0.3 MB.',bars([['Akkhor, all six formats',6.4],['Akkhor, PDF, EPUB and text',6.1]],{max:8,fmt:v=>v+' MB'})),
 ].join(''),
};

/* ---------- the copied line ---------- */
const S=JSON.parse(read('./src/samples.json'));
const esc=s=>s.replace(/&/g,'&amp;').replace(/</g,'&lt;');
const cmp=[['hi','hi'],['none','bn'],['bij','bn']].map(([k,lang],i)=>`<div id="cmp-${k}" role="tabpanel" aria-labelledby="tab-${k}"${i?' hidden':''}><dl class="lines">${S[k].map(([n,t,v])=>`<div class="${n==='Akkhor'?'ok':''}"><dt>${n}</dt><dd class="t" lang="${lang}">${esc(t)}</dd><dd class="v">${v}</dd></div>`).join('')}</dl></div>`).join('');

/* ---------- app screens ---------- */
const reel=[['library-dark','Library','Books in progress first, then every cover.'],['menu','Book menu','Share, shelves, finished, delete.'],['shelves','Shelves','Your own, and automatic ones.'],['controls','Reading','Controls appear with a tap and leave with a tap.'],['scrub','Side bar','Drag it to jump. Each dot is a chapter.'],['contents','Contents','Chapters with their pages.'],['appearance','Appearance','Changes show on the page at once.'],['night','Night','Soft text on black.'],['pdf','PDF page','The page as it was made.'],['reflow','PDF reflow','The same file as flowing text.'],['library-bn','Library in Bangla','The interface can change language.'],['appearance-hi','Appearance in Hindi','Numbers change script too.'],['password','Locked PDF','The password can be kept, encrypted.'],['damaged','Damaged file','It says what happened and what to do.'],['end','End of a book','Marks it finished and offers the next.']].map(([f,t,d])=>`<figure class="ph"><img src="assets/img/app-${f}.webp" width="360" height="800" alt="${t}: ${d}" loading="lazy"><figcaption><b>${t}</b>${d}</figcaption></figure>`).join('');

const fill=h=>h
 .replace('<!-- cmp -->',cmp).replace('<!-- reel -->',reel)
 .replace(/<!-- bars (\w+) -->/g,(_,k)=>charts[k])
 .replace('<!-- cut -->',['বি','জ্ঞা','নে','র',' ','ক্ষু','দ্র',' ','য','ন্ত্র'].map(s=>s===' '?'<span class="sp"> </span>':`<span>${s}</span>`).join(''))
 .replace(/<pre data-code>([\s\S]*?)<\/pre>/g,(_,c)=>`<div class="code"><button class="cp" type="button">Copy</button><pre tabindex="0"><code>${c.replace(/(^|\n)(#(?!\[).*)/g,'$1<span class="cm">$2</span>').replace(/( \/\/ .*)/g,'<span class="cm">$1</span>')}</code></pre></div>`);
const pages=Object.fromEntries(order.map(p=>{const h=read(`./src/pages/${p}.html`);return[p,{title:h.match(/title: (.*?) -->/)[1],html:fill(h.replace(/<!-- title.*?-->\n/,''))}]}));

const mark=`<svg viewBox="0 0 48 48" aria-hidden="true"><rect width="48" height="48" rx="8" fill="#ffc21f"/><g style="isolation:isolate"><circle cx="18" cy="24" r="12.5" fill="#d3145a" style="mix-blend-mode:multiply"/><circle cx="30" cy="24" r="12.5" fill="#2b3fd6" style="mix-blend-mode:multiply"/></g></svg>`;
const links=['https://github.com/MisbahKhan0009/akkhor','https://github.com/MisbahKhan0009/akkhor-reader'];
const top=cur=>`<a class="skip" href="#main">Skip to content</a><header class="top wrap"><a class="brand" href="@home">${mark}Akkhor</a><button class="burger" type="button" aria-expanded="false" aria-controls="menu">Menu</button><nav id="menu" aria-label="Main">${Object.entries(labels).map(([k,v])=>`<a href="@${k}"${k===cur?' aria-current="page"':''}>${v}</a>`).join('')}<a href="${links[0]}">GitHub</a></nav></header>`;
const foot=`<footer class="wrap"><div class="stackv" style="gap:8px"><p class="big" lang="bn">অক্ষর</p><p>A reading engine and an Android reader for Bangla, Hindi and English books. Made by Md. Misbah Khan.</p></div><div><h2>Akkhor</h2><a href="@home">Home</a><a href="@engine">Engine</a><a href="@reader">Reader app</a><a href="@results">Results</a></div><div><h2>Developers</h2><a href="@docs">Docs</a><a href="${links[0]}/blob/main/docs/api/android.md">Android interface</a><a href="${links[0]}/blob/main/docs/PLAN.md">Plan</a><a href="${links[0]}/issues">Issues</a></div><div><h2>Project</h2><a href="@about">About</a><a href="${links[0]}">Engine source</a><a href="${links[1]}">App source</a><a href="@about#about-licence">Licence</a></div></footer>`;
const css=read('./src/site.css'),js=read('./src/site.js');
const size=fs.statSync(new URL('./src/assets/akkhor.wasm',import.meta.url)).size;
const icon=`data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><rect width="48" height="48" rx="8" fill="#ffc21f"/><circle cx="18" cy="24" r="12" fill="#d3145a"/><circle cx="30" cy="24" r="12" fill="#2b3fd6"/><path d="M24 13.600a12 12 0 0 1 0 20.800 12 12 0 0 1 0-20.800z" fill="#24104f"/></svg>')}`;
const about='Akkhor is a reading engine in Rust that keeps Bangla and Hindi letters whole in PDF, EPUB, Kindle and other books, with an offline Android reader in development.';
const search='Website of Akkhor, a Rust reading engine for Bangla and Hindi PDFs and ebooks, and of its Android reader app. Visitors run the real engine in the page: open a book, tap a joined letter, search, switch themes. Other pages explain the engine, show the app, compare results with MuPDF, PDFium and Poppler, and hold the docs. Bold flat colour in marigold, pink and cobalt.';
const doc=(title,body,attrs,extra='')=>`<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>${title}</title>
${extra}<meta name="description" content="${about}">
<meta name="viewport" content="width=device-width,initial-scale=1">
<link rel="icon" href="${icon}">
<link rel="stylesheet" href="site.css">
</head>
<body data-wasm="${size}"${attrs}>
${body}
<script src="site.js"></script>
</body>
</html>
`;
const put=(dir,name,text)=>{fs.mkdirSync(new URL(dir,import.meta.url),{recursive:true});fs.writeFileSync(new URL(dir+name,import.meta.url),text)};
for(const d of ['./dist/','./artifact/']){fs.rmSync(new URL(d,import.meta.url),{recursive:true,force:true});fs.cpSync(new URL('./src/assets',import.meta.url),new URL(d+'assets',import.meta.url),{recursive:true});put(d,'site.css',css);put(d,'site.js',js)}
const multi=h=>h.replace(/href="@(\w+)(#[\w-]+)?"/g,(_,p,a='')=>`href="${p==='home'?'index':p}.html${a}"`);
for(const p of order)put('./dist/',(p==='home'?'index':p)+'.html',multi(doc(pages[p].title,top(p)+`<main id="main">${pages[p].html}</main>`+foot,'')));
put('./dist/','404.html',multi(doc('Page not found | Akkhor',top('')+'<main id="main"><section class="gold wrap hero"><div class="stackv"><h1>This page does not exist</h1><p class="lead">The address may have changed.</p><a class="btn" href="@home">Go to the home page</a></div></section></main>'+foot,'').replace('<head>','<head>\n<base href="/akkhor/">')));
put('./dist/','.nojekyll','');
const single=h=>h.replace(/href="@(\w+)(#[\w-]+)?"/g,(_,p,a)=>`href="${a||'#'+p}"`);
// the artifact host serves .epub, .cbz and .azw3 only as downloads, so the sample books go in as base64 JSON there
{const dir=new URL('./artifact/assets/books/',import.meta.url);for(const f of fs.readdirSync(dir)){fs.writeFileSync(new URL(f+'.json',dir),JSON.stringify(fs.readFileSync(new URL(f,dir)).toString('base64')));fs.rmSync(new URL(f,dir))}}
put('./artifact/','index.html',single(doc('Akkhor website',top('home')+`<main id="main">${order.map(p=>`<div data-page="${p}" id="${p}" data-title="${pages[p].title}"${p==='home'?'':' hidden'}>${pages[p].html}</div>`).join('\n')}</main>`+foot,' data-single',`<meta name="claude:search" content="${search}">\n`)));

/* every link must lead somewhere */
let bad=0;for(const f of fs.readdirSync(new URL('./dist/',import.meta.url)).filter(f=>f.endsWith('.html'))){const h=read('./dist/'+f);for(const [,u] of h.matchAll(/(?:href|src)="([^"]+)"/g)){if(/^(https?:|data:)/.test(u))continue;const[file,id]=u.split('#'),target=file||f;if(u==='/akkhor/')continue;if(!fs.existsSync(new URL('./dist/'+target,import.meta.url))||(id&&!read('./dist/'+target).includes(`id="${id}"`))){console.log('broken',f,u);bad++}}if(/[—–]/.test(h.replace(/<dd class="t".*?<\/dd>/g,'').replace(/value="[^"]*"/g,'').replace(/<style.*?<\/style>/gs,'')))console.log('dash in',f)}
console.log(bad?bad+' broken links':'links ok');
