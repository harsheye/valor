import React from 'react';
import {AbsoluteFill, Audio, Composition, Img, OffthreadVideo, Sequence, registerRoot, spring, staticFile, useCurrentFrame} from 'remotion';
import {asset,red,pos,logo,icon,title,label,photo} from './Board45';

const clamp=(a:number)=>Math.min(1,Math.max(0,a));
function smooth(f:number,d=20){const u=clamp(f/d);return u*u*(3-2*u)}
const pop=(f:number)=>spring({fps:60,frame:f,config:{mass:.65,damping:18,stiffness:250}});
const center=(text:string,y:number,size=36,color='#e2e1ee')=><div style={{...pos(0,y),width:1920,textAlign:'center',fontSize:size,fontWeight:550,color}}>{text}</div>;
const cursor=(x:number,y:number,t:number)=> <div style={{...pos(x,y),transform:'scale('+(1-.18*Math.exp(-t*t/24))+')'}}>
 <div style={{...pos(-57,-57),width:114,height:114,borderRadius:80,border:'5px solid #ff5869',opacity:t<0?0:1-smooth(t,22),transform:'scale('+smooth(t,21)+')'}}/>
 <svg width="54" height="64" style={{filter:'drop-shadow(1px 4px 6px black)'}}><path d="M3 3L9 52 21 39 31 59 42 53 31 34 49 32Z" fill="white" stroke="#17151d" strokeWidth="3"/></svg></div>;
const ring=(x:number,y:number,w:number,h:number,t:number,color=red)=><div style={{...pos(x,y),width:w,height:h,border:'4px solid '+color,borderRadius:18,boxShadow:'0 0 36px '+color+'66',opacity:smooth(t,7),transform:'scale('+(1.1-.1*pop(t))+')'}}/>;
const clip=(src:string,from:number,seek:number,speed:number,x:number,y:number,w:number,h:number,l:number,top:number,z:number)=>
 <Sequence layout="none" from={from} key={src+':'+from+':'+top}><div style={{...pos(x,y),width:w,height:h,borderRadius:25,overflow:'hidden',boxShadow:'0 0 0 2px #ffffff2c,0 26px 70px #0008'}}>
 <OffthreadVideo muted src={asset(src+'.mp4')} startFrom={Math.round(seek*60)} playbackRate={speed} style={{...pos(-l*z,-top*z),width:1280*z}}/></div></Sequence>;
const move=(children:React.ReactNode,t:number,dx=110,dy=0,scale=.96)=>{
 const u=1-pop(t);
 return <AbsoluteFill style={{opacity:smooth(t,7),transform:'translate('+dx*u+'px,'+dy*u+'px) scale('+(1-(1-scale)*u)+')'}}>{children}</AbsoluteFill>
};
const starts=[0,3,5,8,11,17,23,29,33,35,37,41].map(x=>x*60);
const names=['#8c122e','#56341a','#35215e','#402353','#902616','#05496b','#35216b','#73172c','#432775','#063e62','#113652','#7e0c28'];
const Film=()=>{
 const f=useCurrentFrame(),i=starts.filter(x=>x<=f).length-1,b=starts[i],t=f-b;
 const body=()=>{
 if(i===0){
 const u=smooth(t-83,25),w=pop(t-91);
 return <>
 <svg width="1920" height="1080">{[0,1,2].map(j=><ellipse key={j} cx="960" cy="415" rx={435+j*184} ry={170+j*60} fill="none" stroke="#ff99a83d" strokeWidth="2" transform={'rotate('+(-19+t*.09)+' 960 415)'}/>)}</svg>
 {[[-563,85,-26],[-164,-241,12],[550,-88,22]].map(([x,y,r],j)=>{
 const v=(1-u)*(1+1.25*(1-pop(t-6*j)));
 return <div key={j} style={{...pos(910+x*v,365+y*v),width:100,height:100,opacity:(1-u)*smooth(t-6*j,9),transform:'scale('+(1.32-u)+')'}}>{icon(j,0,0,r*v)}<div style={{...pos(-110,116),width:320,textAlign:'center',fontWeight:600,fontSize:27}}>{['magnet:','Solstice.zip','Folder'][j]}</div></div>
 })}
 <div style={{...pos(825,280),width:270,height:270,transform:'scale('+(pop(t-18)*.69+.39*w)+')',opacity:smooth(t-17,10)}}>{logo(0,0,270)}</div>
 {move(title('Your library. Your cinema.',764,123),t-8,0,70)}</>}
 if(i===1)return <>{title('Browse This PC.',75,114)}
 {photo('devices2',266,268,1388,741,63,60,2.05)}
 {ring(292,495,590,394,t-35,'#ffbe51')}
 {cursor(1140-541*smooth(t-5,42),865-129*smooth(t-5,42),t-51)}</>;
 if(i===2){
 const q=smooth(t-72,26);
 return <>{title('Scan it. Find it.',76,117)}
 {clip('find',b,.57,1.58,207,267,1506,702,43+272*q,0,1.97+.39*q)}
 {t>39&&t<93&&cursor(480+692*smooth(t-39,45),489-182*smooth(t-39,45),t-84)}
 {ring(354,703,1216,105,t-138)}
 </>}
 if(i===3)return <>{title('TMDB & IntroDB.',85,110)}
 {photo('integrations',96,266,1728,647,64,58,1.5)}
 {ring(115,557,821,89,t-12,'#ba8aff')}{ring(977,650,815,92,t-82,'#ba8aff')}
 {move(label('TMDB  /  Title matching',109,947,'#e0ccff',39),t-10,0,40)}
 {move(label('IntroDB  /  Intro timestamps',980,947,'#e0ccff',39),t-80,0,40)}</>;
 if(i===4||i===5){
 const mag=i===5,k=t-90,p=t-210,play=t-240;
 const info=mag?'Magnet to episode.':'Play the ZIP. Skip the extraction.';
 return <>{title(info,64,mag?112:100)}
 {t<90?<>
 {photo(t<21?'blank':mag?'magnet':'url',300,260,1320,676,363,219,2.38)}
 {cursor(680+697*smooth(t-22,37),582+242*smooth(t-22,37),t-65)}
 </>:<>
 <AbsoluteFill style={{opacity:1-smooth(play-18,30),transform:'translateX('+(-250*smooth(play-18,30))+'px)'}}>{move(<>{photo(mag?'nestedpick':'sel',95,241,705,754,324,30,1.116)}
 {t>=142&&t<240&&cursor(649-491*smooth(k-36,72),641-(mag?148:226)*smooth(k-36,72),p)}</>,k,-165)}</AbsoluteFill>
 {play<0?move(mag?<><svg width={1920} height={1080}>
 {[0,1,2,3,4].map(j=>{
 const y=335+j*123; return <g key={j}><path d={'M944 '+y+' C1170 '+y+' 1260 578 1570 578'} stroke="#80d4fd55" strokeWidth={3} fill="none"/><circle cx={944} cy={y} r={15} fill="#a0eeff"/>
 {[0,1,2,3].map(n=>{const u=((k+9*j+15*n)%60)/60;return <rect key={n} x={944+626*u} y={y+(578-y)*u*u*(3-2*u)-7} width={18} height={14} fill="#6aeafc"/>})}</g>})}</svg>
 <div style={{...pos(1560,525),width:100,height:100,transform:'scale('+1.52*pop(k-24)+')'}}>{icon(1,0,0,0)}</div>
 {label('Solstice.zip',1498,715,'white',42)}{label('Peer pieces',895,886,'#afeaff',39)}</>:<>
 {label('Solstice.zip',889,322,'white',66)}
 <div style={{...pos(895,467),width:920,height:215,borderRadius:20,overflow:'hidden',background:'repeating-linear-gradient(90deg,#ffffff20 0px 16px,#ffffff0c 16px 20px)'}}>
 {[[0,3],[5084749,5154477],[0,29],[79,643609]].map(([a,c],j)=><div key={j} style={{...pos(a*920/5154478,0),height:215,width:(c-a+1)*920/5154478*smooth(k-12-j*17,20),background:red}}/>)}</div>
 {label('HTTP byte ranges',892,735,'#ffa18a',45)}
 {label(k<63?'5,084,749 – 5,154,477':'79 – 643,609',894,813,'#ffffff',48)}
 </>,k):move(<>{clip(mag?'moon':'sunset',b+240,0,mag?.66:1,845-574*smooth(play-28,42),284-65*smooth(play-28,42),960+418*smooth(play-28,42),540+235*smooth(play-28,42),0,0,(960+418*smooth(play-28,42))/1280)}</>,play,145)}
 </>}
 {mag&&center('Local test seed  •  Public speeds depend on available peers.',1012,34)}
 </>}
 if(i===6){
 const plex=t>=150,sub=plex?t-150:t;
 const rows=plex?[['GET /library/sections','Plex libraries'],['GET /library/sections/{id}/all','titles']]:[['POST /Users/AuthenticateByName','AccessToken'],['GET /Users/{id}/Items','Items[]']];
 return <>{title('Your servers, one player.',77,110)}
 {t<300?move(<>
 {sub<84?clip(plex?'plex':'jelly',b+(plex?150:0),.54,1.8,96,306,817,548,149,293,1.53):photo(plex?'pdone':'jdone',96,306,817,548,149,293,1.53)}
 <div style={{...pos(979,317),fontFamily:'Menlo, monospace',fontSize:40,letterSpacing:-1.6}}>
 {rows.map(([req,res],j)=><div key={req} style={{marginBottom:50,height:117}}>{req.slice(0,Math.floor(clamp((sub-6-42*j)/25)*req.length))}<div style={{marginTop:11,color:'#c195ff',opacity:smooth(sub-30-j*42,8)}}>→ {res}</div></div>)}
 {!plex&&<div style={{fontSize:33,opacity:smooth(sub-82,8)}}>Without a user ID → GET /Items</div>}</div></>,sub,65):<>
 <AbsoluteFill style={{opacity:smooth(t-310,12)}}>{photo('servergrid',314,256,1292,602,60,0,2.52)}</AbsoluteFill>
 {[0,1].map(j=>{const v=1-pop(t-300-j*4);return <div key={j} style={{...pos(367+j*594+v*850,410+v*120),opacity:1-smooth(t-316,7)}}>{photo('servergrid',0,0,557,415,82+j*237,61,2.52)}</div>})}</>}
 {center('Test server  /  Valor Share compatibility mode',940,37)}</>}
 if(i===7){
 const idx=Math.min(2,Math.floor((t-60)/60)),u=t%60;
 return <>{title('Switch your theme.',48,107)}
 {t<60?<>{clip('skins',b,.45,1.7,116,282,1688,566,77,23,1.45)}{cursor(1520-1169*smooth(t,22),691-134*smooth(t,22),22)}</>:<>
 {move(clip('looks',b+60*(idx+1),[3.45,5.42,7.43][idx],1,313,193,1294,728,0,0,1.011),u,74)}
 {center(['Netflix','OLED Black','VLC Classic'][idx],952,53,'white')}</>}</>}
 if(i===8)return <>{title('Revisit your watch history.',78,107)}
 {photo('watch',278,247,1364,718,167,78,1.36)}
 {ring(299,278,1311,301,t-9,'#b57eff')}
 {ring(301,792,1310,140,t-57,'#b57eff')}</>;
 if(i===9)return <>{title('Play your music.',65,111)}
 {clip('media',b,6.19,1.67,303,248,1314,653,56,58,1.67)}
 {clip('media',b,6.19,1.67,303,924,1314,76,0,646,1.027)}
 {t<58&&cursor(867-346*smooth(t,23),740-135*smooth(t,23),29)}</>;
 if(i===10){
 const n=Math.min(4,Math.floor(t/45)),u=t-n*45;
 const [src,l,y,width,height]=([['share',137,218,1110,382],['cast2',466,29,695,398],['form4.6',143,223,900,297],['controls',770,330,503,279],['eq',769,177,496,229]] as const)[n];
 const z=Math.min(1570/width,731/height)*(1+.042*smooth(u,52));
 return <>{title(['Valor Share.','Cast to a screen.','SyncPlay.','HDR tone mapping.','10-band EQ.'][n],86,111)}
 {move(photo(src,960-width*z/2,609-height*z/2,width*z,height*z,l,y,z),u,0,46,.95)}</>}
 return <>{move(<>{logo(671,195,159)}<div style={{...pos(863,188),fontWeight:790,fontSize:142,letterSpacing:-9}}>Valor</div></>,t,0,-70)}
 {move(title('Free and open source.',446,129),t-10,0,60)}
 {move(center('Windows, macOS, Linux (from source).',649,53),t-20,0,45)}
 {move(center('valorplayer.site',848,67,'#ff6575'),t-32,0,40)}</>
 };
 return <AbsoluteFill style={{background:'#06060b',fontFamily:'Inter45, sans-serif',color:'white'}}>
 <style>{'@font-face{font-family:Inter45;src:url("'+asset('Inter.ttf')+'")}'}</style>
 <Audio src={asset('score.wav')}/>
 <AbsoluteFill style={{background:'radial-gradient(ellipse 70% 72% at '+(49+5*Math.sin(t*.012))+'% 50%,'+names[i]+',#0b0b13 70%,#050608)',opacity:1-smooth(f-2682,18)}}>
 <AbsoluteFill key={i} style={{transform:'translateY('+(1-pop(t))*42+'px) scale('+(1+.014*t/((starts[i+1]||2700)-b))+')',clipPath:'inset(0 '+(100-100*smooth(t+2,10))+'% 0 0)'}}>{body()}</AbsoluteFill></AbsoluteFill></AbsoluteFill>
};
registerRoot(()=> <Composition id="ValorFilm45" component={Film} durationInFrames={2700} fps={60} width={1920} height={1080}/>);
