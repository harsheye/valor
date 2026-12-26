const {bundle}=require('@remotion/bundler');
const {selectComposition,renderStill}=require('@remotion/renderer');
(async()=>{
 require('node:fs').mkdirSync('out/check45', {recursive:true});
 const serveUrl=await bundle({entryPoint:require.resolve('./src/Film45.tsx')});
 const composition=await selectComposition({serveUrl,id:'ValorFilm45'});
 const frames=[45,143,244,323,366,449,600,707,849,988,1091,1178,1343,1449,1520,1618,1700,1785,1831,1940,2040,2176,2250,2296,2334,2380,2446,2618];
 for(const [i,frame] of frames.entries()){
 await renderStill({serveUrl,composition,frame,scale:0.25,output:'out/check45/'+i+'.png',imageFormat:'png'});
 }
})().catch(e=>{console.error(e);process.exit(1)});
