const {chromium}=require('../../../devs/node_modules/playwright-core');
const fs=require('fs');
(async()=>{
const browser=await chromium.launch({executablePath:process.env.HOME+'/Library/Caches/ms-playwright/chromium_headless_shell-1260/chrome-headless-shell-mac-arm64/chrome-headless-shell'});
const p=await browser.newPage({viewport:{width:1728,height:2380}});
const titles=['Hook','This PC','Scan and search','TMDB and IntroDB','HTTP ZIP','Magnet + ZIP','Jellyfin and Plex','Theme switching','History','Music','Feature montage','End card'];
const cuts=['00–03','03–05','05–08','08–11','11–17','17–23','23–29','29–33','33–35','35–37','37–41','41–45'];
const html='<style>body{background:#15151c;color:white;font:26px Helvetica;margin:52px}header,section{display:flex;align-items:center;justify-content:space-between}header{margin:0 0 38px;font-size:42px;font-weight:bold;letter-spacing:-1px}main{display:grid;grid-template-columns:1fr 1fr;gap:38px 32px}img{width:796px;display:block}section{margin-bottom:14px}b{color:#ff6578;font:22px Menlo}aside{padding:68px 40px;font-size:32px;line-height:1.6;color:#cbcbd5}strong{font-size:38px;color:white}</style><header>Valor &nbsp; / &nbsp; Storyboard 02 <b>45 SEC　·　1920 × 1080　·　60 FPS</b></header><main>'+titles.map((x,i)=>'<div><section>'+x+'<b>'+cuts[i]+' s</b></section><img src="data:image/png;base64,'+fs.readFileSync('storyboard/v2/'+String(i+1).padStart(2,'0')+'.png').toString('base64')+'"></div>').join('')+'</main>';
await p.setContent(html);await p.screenshot({path:'storyboard/v2/Valor45.png',fullPage:true});await browser.close()})()
