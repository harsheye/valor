const {bundle}=require('@remotion/bundler');
const {selectComposition,renderStill}=require('@remotion/renderer');
(async()=>{
 const serveUrl=await bundle({entryPoint:require.resolve('./src/Still45.tsx')});
 const composition=await selectComposition({serveUrl,id:'Valor45'});
 for(const [i,frame] of [90,244,426,585,909,1300,1530,1880,2050,2170,2440,2580].entries()){
 await renderStill({serveUrl,composition,frame,output:'storyboard/v2/'+String(i+1).padStart(2,'0')+'.png',imageFormat:'png'});
 }
})().catch(e=>{console.error(e);process.exit(1)});
