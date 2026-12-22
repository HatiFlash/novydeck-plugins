// Store artwork: one icon per action and one presentation picture per plugin.
// npm i --no-save playwright @icon-park/svg && node first-party/tools/make_store_art.js . [plugin]
const {chromium}=require('playwright'),fs=require('fs'),path=require('path');
const icons=require(process.env.ICONPARK||'@icon-park/svg');
const root=process.argv[2], only=process.argv[3];
const ART={
 clock:{Clock:'Time',Timer:'Timer',Stopwatch:'Stopwatch'},
 counter:{Counter:'AddOne','Quick Note':'Notes',Clipboard:'Copy'},
 sysmonitor:{CPU:'Cpu',RAM:'Memory',GPU:'DashboardTwo',Temperature:'Thermometer'},
 nowplaying:{'Play / Pause':'Play',Next:'GoEnd',Previous:'GoStart'},
 oledsaver:{'OLED Saver':'Moon'},
 rtssosd:{'RivaTuner OSD':'ChartLine'},
 signalrgb:{'SignalRGB lighting ON/OFF':'Platte'},
 homeassistant:{'Toggle entity':'SwitchButton','Call service':'Lightning','Display state':'Dashboard','Automatic state':'SmartOptimization','Brightness +/-':'Brightness','Color temperature +/-':'Thermometer','Cycle themes':'PlayCycle','Scene / effect':'Magic','Scenes folder':'FolderOpen'},
 googleassistant:{'Send Command':'Voice'},
 googlehome:{'Control device or room':'Home'},
 wallpaperengine:{'Open wallpaper':'Picture','Open playlist':'MusicMenu','Next wallpaper':'GoEnd','Open profile (all screens)':'User','Pause / Play (all screens)':'Pause','Play (all screens)':'Play','Stop (all screens)':'Square','Stop / Play (all screens)':'Power','Mute (all screens)':'VolumeMute','Unmute (all screens)':'VolumeNotice'},
 pcactivity:{'Refresh PC activity':'Refresh'},
 weather:{'Current Weather':'SunOne',Forecast:'Cloudy'},
};
const NAMES={clock:'Clock',counter:'Counter',sysmonitor:'System Monitor',nowplaying:'Now Playing',oledsaver:'OLED Saver',rtssosd:'RivaTuner OSD',signalrgb:'SignalRGB Lighting',homeassistant:'Home Assistant',googleassistant:'Google Assistant Command',googlehome:'Google Home',wallpaperengine:'Wallpaper Engine',pcactivity:'PC Activity',weather:'Weather'};
const slug=s=>s.toLowerCase().replace(/\+\/-/g,'').replace(/[^a-z0-9]+/g,'-').replace(/^-|-$/g,'');
const mix=(a,b,t)=>a.map((v,i)=>Math.round(v+(b[i]-v)*t)), css=c=>`rgb(${c})`;
const tile=(name,size,top,bottom)=>`<div class=tile style="width:${size}px;height:${size}px;border-radius:${size*.2}px;background:linear-gradient(160deg,${css(mix(top,[255,255,255],.10))},${css(bottom)})">${icons[name]({theme:'outline',size:size*.6,fill:'#fff',strokeWidth:3.4,strokeLinecap:'round',strokeLinejoin:'round'})}</div>`;
const base=`<style>*{margin:0;box-sizing:border-box}body{font-family:"DejaVu Sans",sans-serif;background:transparent;overflow:hidden}.tile{display:grid;place-items:center}.tile svg{display:block}</style>`;
(async()=>{
 const b=await chromium.launch(), shot=await b.newPage({viewport:{width:256,height:256}}),page=await b.newPage({viewport:{width:1600,height:900},deviceScaleFactor:.8});
 // White pictograms, composed on the key images by make_icons.py.
 const glyphs=path.join(root,'first-party/tools/glyphs'); fs.mkdirSync(glyphs,{recursive:true});
 for(const icon of new Set(Object.values(ART).flatMap(Object.values))){
  if(!icons[icon])throw Error('missing icon: '+icon);
  await shot.setContent(base+icons[icon]({theme:'outline',size:256,fill:'#fff',strokeWidth:3.8,strokeLinecap:'round',strokeLinejoin:'round'}));
  await shot.screenshot({path:path.join(glyphs,icon+'.png'),omitBackground:true});
 }
 for(const [id,actions] of Object.entries(ART)){
  if(only&&only!==id)continue;
  const out=path.join(root,'first-party/screenshots',id); fs.mkdirSync(path.join(out,'actions'),{recursive:true});
  const logo='data:image/png;base64,'+fs.readFileSync(path.join(root,`first-party/plugins/com.novydeck.${id}.sdPlugin/images/plugin@2x.png`)).toString('base64');
  await page.setContent(base);
  const [top,bottom]=await page.evaluate(async src=>{const i=new Image;i.src=src;await i.decode();const c=document.createElement('canvas');c.width=c.height=144;const x=c.getContext('2d');x.drawImage(i,0,0);return[[72,12],[72,132]].map(([a,b])=>[...x.getImageData(a,b,1,1).data].slice(0,3))},logo);
  for(const [name,icon] of Object.entries(actions)){
   await shot.setContent(base+tile(icon,256,top,bottom));
   await shot.screenshot({path:path.join(out,'actions',slug(name)+'.png'),omitBackground:true,clip:{x:0,y:0,width:256,height:256}});
  }
  // 3D deck: the plugin keys are lit, the others stay dark.
  const list=Object.values(actions),n=list.length;
  const [cols,rows]=n===10?[5,2]:n>4?[5,3]:n===4||n===2?[4,3]:[3,3];
  // One or two actions: close-up, the deck runs out of the frame.
  const size=n===1?330:n===2?212:cols===5?150:cols===4?178:200,gap=size*.13,cells=Array(cols*rows).fill('');
  const lit=n===10?[...Array(10).keys()]:n===9?[1,2,3,6,7,8,11,12,13]:n===4?[4,5,6,7]:n===3?[3,4,5]:n===2?[5,6]:[4];
  list.forEach((icon,i)=>cells[lit[i]]=tile(icon,size*.86,top,bottom));
  const back=mix(mix(top,bottom,.5),[6,8,14],.62), dark=mix(bottom,[4,5,9],.86), words=NAMES[id];
  await page.setContent(base+`<style>
  .scene{position:relative;overflow:hidden;width:1600px;height:900px;background:radial-gradient(900px 760px at 70% 46%,${css(mix(top,[8,10,16],.42))},transparent 72%),linear-gradient(120deg,${css(back)},${css(dark)})}
  .text{position:absolute;z-index:2;left:104px;top:0;height:900px;width:520px;display:flex;flex-direction:column;justify-content:center;gap:34px;color:#fff}
  .text img{width:148px;height:148px;filter:drop-shadow(0 22px 34px rgba(0,0,0,.45))}
  .text h1{font-size:${words.length>16?60:70}px;line-height:1.08;letter-spacing:-2px;font-weight:700}
  .stage{position:absolute;left:620px;top:0;width:960px;height:900px;perspective:1900px;display:grid;place-items:center}
  .deck{position:relative;transform:rotateX(34deg) rotateY(-14deg) rotateZ(9deg);transform-style:preserve-3d;padding:${gap*1.7}px;border-radius:${size*.32}px;display:grid;grid-template-columns:repeat(${cols},${size}px);gap:${gap}px;background:linear-gradient(150deg,#3a404c,#181b22 55%,#101217);box-shadow:inset 0 3px 2px rgba(255,255,255,.30),inset 0 -3px 3px rgba(0,0,0,.6),0 6px 0 #0d0f13,0 12px 0 #0b0d11,0 18px 0 #090a0e,0 24px 0 #07080b,0 90px 90px rgba(0,0,0,.6)}
  .key{width:${size}px;height:${size}px;border-radius:${size*.2}px;display:grid;place-items:center;background:linear-gradient(160deg,#343a46,#15181e);transform:translateZ(16px);box-shadow:inset 0 2px 1px rgba(255,255,255,.22),0 3px 0 #0c0e12,0 7px 0 #090a0d,0 16px 18px rgba(0,0,0,.55)}
  .key:not(.on)::after{content:"";width:86%;height:86%;border-radius:17%;background:#090b0f;box-shadow:inset 0 5px 9px #000}
  .key.on{box-shadow:inset 0 2px 1px rgba(255,255,255,.28),0 3px 0 #0c0e12,0 7px 0 #090a0d,0 16px 18px rgba(0,0,0,.55),0 0 54px rgba(${mix(top,[255,255,255],.2)},.42)}
  </style><div class=scene><div class=text><img src="${logo}"><h1>${words}</h1></div><div class=stage><div class=deck>${cells.map(c=>`<div class="key${c?' on':''}">${c}</div>`).join('')}</div></div></div>`);
  await page.screenshot({path:path.join(out,'keys.png')});
  console.log(id,css(top),css(bottom),fs.statSync(path.join(out,'keys.png')).size>>10,'Ko');
 }
 await b.close();
})();
