// White pictograms, composed on the key images by make_icons.py and drawn by the plugins.
// npm i --no-save playwright @icon-park/svg && node first-party/tools/make_glyphs.js
const {chromium}=require('playwright'),fs=require('fs'),path=require('path');
const icons=require(process.env.ICONPARK||'@icon-park/svg');
const folder=path.join(__dirname,'glyphs');
(async()=>{
 const b=await chromium.launch(),page=await b.newPage({viewport:{width:256,height:256}});
 for(const file of fs.readdirSync(folder).filter(f=>f.endsWith('.png'))){
  const icon=path.parse(file).name;
  if(!icons[icon])throw Error('missing icon: '+icon);
  await page.setContent('<style>*{margin:0}svg{display:block}</style>'+icons[icon]({theme:'outline',size:256,fill:'#fff',strokeWidth:3.8,strokeLinecap:'round',strokeLinejoin:'round'}));
  await page.screenshot({path:path.join(folder,file),omitBackground:true});
 }
 await b.close();
})();
