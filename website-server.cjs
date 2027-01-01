const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const root = path.join(__dirname,'website');
const types = {'.html':'text/html; charset=utf-8','.css':'text/css','.js':'text/javascript','.png':'image/png','.mp4':'video/mp4','.svg':'image/svg+xml'};
const routes = new Map([['/','index.html'],['/index.html','index.html'],['/about','about/index.html'],['/about/','about/index.html'],['/about/index.html','about/index.html'],['/styles.css','styles.css'],['/app.js','app.js'],['/projects.css','projects.css'],['/projects.js','projects.js']]);
Object.assign(types,{'.webp':'image/webp','.jpg':'image/jpeg'});
for(const file of ['motion.css','motion.js','vendor/gsap.min.js','vendor/ScrollTrigger.min.js','vendor/lenis.min.js','assets/trailer-poster.jpg']) routes.set('/'+file,file);
http.createServer((req,res)=>{
 const url=req.url.split('?')[0];
 const file=routes.get(url)||(/^\/assets\/(?:[\w-]+\.(?:png|mp4|svg)|v3\/[\w-]+\.webp)$/.test(url)&&url.slice(1));
 if(!file||!['GET','HEAD'].includes(req.method))return res.writeHead(404).end();
 const filename=path.join(root,file);
 fs.lstat(filename,(error,stat)=>{
 if(error||!stat.isFile())return res.writeHead(404).end();
 const size=stat.size;
 const range=/^bytes=(\d+)-(\d*)$/.exec(req.headers.range||'');
 const start=range?Number(range[1]):0;
 const end=range?.[2]?Math.min(size-1,Number(range[2])):size-1;
 if(start>end)return res.writeHead(416,{'Content-Range':'bytes */'+size}).end();
 if(range)res.setHeader('Content-Range','bytes '+start+'-'+end+'/'+size);
 res.writeHead(range?206:200,{'Content-Type':types[path.extname(file)],'Content-Length':end-start+1,'Accept-Ranges':'bytes','Cache-Control':file.startsWith('assets/')?'public, max-age=86400':'no-cache','X-Content-Type-Options':'nosniff'});
 if(req.method==='HEAD')return res.end();
 const stream=fs.createReadStream(filename,{start,end});
 res.on('close',()=>stream.destroy());
 stream.on('error',()=>res.destroy()).pipe(res);
 });
}).listen(Number(process.env.PORT || 8080),'127.0.0.1');
