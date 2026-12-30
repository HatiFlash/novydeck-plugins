// Traits des pictogrammes animés, pris dans IconPark : chaque trait bouge séparément sur la touche.
// ICONPARK=<dossier de @icon-park/svg> node first-party/tools/make_paths.js > novydeck-sdk/src/icon_paths.rs
const icons=require(process.env.ICONPARK||'@icon-park/svg');
const names={MICROPHONE:'Microphone',SOUNDWAVE:'SoundWave',SPEAK:'PeopleSpeak',HEADSET:'Headset',SPEAKER:'VolumeNotice',PERSON:'People',ERASER:'ClearFormat',PICTURE:'Picture',FOCUS:'Focus',EYES:'Eyes',SUN:'SunOne',AUTOFOCUS:'AutoFocus',WAND:'MagicWand',FILM:'Film',REPLAY:'ReplayMusic',HISTORY:'History',RECORD:'VideoTwo',SCREENSHOT:'ScreenshotOne',LAYERS:'Layers',STATS:'ChartHistogram',DASHBOARD:'DashboardTwo',SHUTTER:'Camera',FILTER:'Filter',PEOPLE:'Peoples',MESSAGE:'Message',HANGUP:'PhoneOff',WEBCAM:'MonitorCamera',UNDO:'Undo',BRIGHTNESS:'Brightness',CONTRAST:'Contrast',SATURATION:'ColorFilter',THERMOMETER:'Thermometer',LIGHTNING:'Lightning',DIAMOND:'Diamond',CURVE:'ChartLine',PALETTE:'Platte'};
const n=v=>String(+(+v).toFixed(3));
function rounded(x,y,w,h,r){const k=r*0.44772,R=x+w,B=y+h;return r?`M${n(x+r)} ${n(y)}H${n(R-r)}C${n(R-k)} ${n(y)} ${n(R)} ${n(y+k)} ${n(R)} ${n(y+r)}V${n(B-r)}C${n(R)} ${n(B-k)} ${n(R-k)} ${n(B)} ${n(R-r)} ${n(B)}H${n(x+r)}C${n(x+k)} ${n(B)} ${n(x)} ${n(B-k)} ${n(x)} ${n(B-r)}V${n(y+r)}C${n(x)} ${n(y+k)} ${n(x+k)} ${n(y)} ${n(x+r)} ${n(y)}Z`:`M${n(x)} ${n(y)}H${n(R)}V${n(B)}H${n(x)}Z`;}
console.log('//! Fabriqué par `tools/make_paths.js` à partir d’IconPark (Apache 2.0) ; ne pas modifier à la main.');
console.log('//! La suite, pour la route, vient de `tools/road_icons.json`, dessinée pour NovyDeck.');
console.log('//! Un `*` en tête : le trait est aussi rempli.');
for(const [name,icon] of Object.entries(names)){
 if(!icons[icon])throw Error('missing icon: '+icon);
 const svg=icons[icon]({theme:'outline',size:48,fill:'#fff',strokeWidth:3.8,strokeLinecap:'round',strokeLinejoin:'round'}).replace(/<defs>.*?<\/defs>/gs,'');
 const parts=[];
 for(const [tag,kind] of svg.matchAll(/<(path|rect|circle)\b[^>]*>/g)){
  const a=k=>(tag.match(new RegExp(`\\s${k}="([^"]*)"`))||[])[1];
  const filled=a('fill')==='#fff',stroked=!!a('stroke');
  if(!filled&&!stroked)continue;
  let d;
  if(kind==='path')d=a('d').replace(/-?\d*\.?\d+(e-?\d+)?/g,n);
  else if(kind==='rect')d=rounded(+(a('x')||0),+(a('y')||0),+a('width'),+a('height'),+(a('rx')||0));
  else{const m=(a('transform')||'').match(/matrix\(([^)]*)\)/),r=+a('r'),c=m?m[1].split(' ').slice(4):[a('cx'),a('cy')];d=rounded(c[0]-r,c[1]-r,2*r,2*r,r);}
  if(/[^MLHVCZ0-9.\s-]/.test(d))throw Error(icon+': '+d);
  parts.push((filled?(stroked?'*':'!'):'')+d);
 }
 console.log(`pub const ${name}: &[&str] = &[\n${parts.map(p=>`    "${p}",`).join('\n')}\n];`);
}

for(const [name,parts] of Object.entries(require('./road_icons.json')))console.log(`pub const ${name}: &[&str] = &[\n${parts.map(p=>`    "${p}",`).join('\n')}\n];`);
