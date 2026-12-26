import React from 'react';
import {registerRoot, Composition, AbsoluteFill, Img, staticFile, spring, useCurrentFrame} from 'remotion';

const asset=(s:string)=>staticFile('board45/'+s);
const red='#ff495e', muted='#bbbcca';
const pos=(left:number,top:number):React.CSSProperties=>({position:'absolute',left,top});
const photo=(src:string,x:number,y:number,w:number,h:number,l:number,t:number,z:number)=>
 <div style={{...pos(x,y),width:w,height:h,overflow:'hidden',borderRadius:26,boxShadow:'0 0 0 2px #ffffff29,0 32px 75px #0009'}}>
 <Img src={asset(src+'.png')} style={{...pos(-l*z,-t*z),width:1280*z}}/></div>;
const label=(s:string,x:number,y:number,c=muted,size=30)=><div style={{...pos(x,y),fontSize:size,color:c,letterSpacing:1.3,fontWeight:580}}>{s}</div>;
const logo=(x:number,y:number,w:number)=><Img src={staticFile('valor.png')} style={{...pos(x,y),width:w,borderRadius:w*.22,boxShadow:'0 20px 90px #e52b4130'}}/>;
const screen=(s:string,x:number,y:number,w:number)=>photo(s,x,y,w,w*9/16,0,0,w/1280);
const title=(s:string,top=88,size=104)=><div style={{...pos(0,top),width:'100%',textAlign:'center',fontSize:size,fontWeight:760,letterSpacing:'-.061em',lineHeight:1.04}}>{s.slice(0,-1)}<span style={{color:red}}>.</span></div>;
const art=['M16 12v25a16 16 0 0032 0V12H37v25a5 5 0 01-10 0V12z M16 21h11m10 0h11','M13 5h25l13 13v41H13z M38 5v14h13 M28 7v5h6v5h-6v5h6v5h-6v5h6v5 M26 38h10v9H26z','M5 15q0-5 5-5h16l7 8h21q5 0 5 5v26q0 5-5 5H10q-5 0-5-5z M5 26h54'];
const icon=(i:number,x:number,y:number,r:number)=><svg key={i} viewBox="0 0 64 64" style={{...pos(x,y),width:100,transform:'rotate('+r+'deg)',filter:'drop-shadow(0 0 28px #ff394e88)'}}><path d={art[i]} stroke="#ff8691" fill="#5a1727" strokeWidth="3.2" strokeLinejoin="round"/></svg>;
const Board=()=>{
 const f=useCurrentFrame(),s=f/60;
 const starts=[0,3,5,8,11,17,23,29,33,35,37,41];
 const slot=starts.filter(start=>start<=s).length-1;
 const scene=[0,7,1,8,2,3,4,9,10,11,5,6][slot];
 const t=f-starts[slot]*60;
 const ease=spring({fps:60,frame:t,config:{damping:15,stiffness:140}});
 const close=spring({fps:60,frame:t-100,config:{damping:18}});
 const plex=t>=180;
 const hue=['#741129','#262150','#802219','#034865','#402572','#0c4262','#681024','#543119','#342254','#74162b','#35245a','#063f63'][scene];
 return <AbsoluteFill style={{background:'radial-gradient(ellipse 68% 72% at 50% 49%,'+hue+',#0b0b13 70%,#050608)',color:'white',fontFamily:'Inter45, sans-serif'}}>
 <style>{'@font-face{font-family:Inter45;src:url("'+asset('Inter.ttf')+'")}'}</style>
 <AbsoluteFill style={{opacity:Math.min(1,ease),transform:'translateY('+((1-ease)*65)+'px)'}}>
 {scene===0&&<>
 <svg width="1920" height="1080">{[0,1,2].map(i=><ellipse key={i} cx="960" cy="420" rx={490+i*160} ry={160+i*60} fill="none" stroke="#ff99a82b" strokeWidth="2" transform="rotate(-12 960 420)"/>)}</svg>
 <div style={{opacity:Math.max(0,1-close),...pos(0,0),transformOrigin:'960px 408px',transform:'scale('+(1-close)+')'}}>{icon(0,360,455,-30)}{icon(1,618,146,-15)}{icon(2,1430,230,14)}</div>
 {logo(831,277,258)}{title('Your library. Your cinema.',742,124)}</>}
 {scene===7&&<>
 {title('Browse This PC.',88,117)}
 {photo('devices2',266,274,1388,741,63,60,2.05)}
 </>}
 {scene===8&&<>
 {title('TMDB & IntroDB.',77,115)}
 {photo('integrations',98,281,1724,604,64,50,1.5)}
 {label('TMDB  /  Title matching',109,934,'#e0ccff',38)}
 {label('IntroDB  /  Intro timestamps',985,934,'#e0ccff',38)}
 </>}
 {scene===9&&<>
 {title('Switch your theme.',54,111)}
 {photo('themepick',168,213,1584,341,90,100,1.37)}
 {['skin2','skin4','skin8'].map((name,i)=><React.Fragment key={name}>
 {screen(name,125+i*567,600,533)}
 {label(['Default','Netflix','VLC Classic'][i],129+i*567,934,'white',36)}
 </React.Fragment>)}
 </>}
 {scene===10&&<>
 {title('Revisit your watch history.',85,105)}
 {photo('watch',278,264,1364,715,167,78,1.36)}
 </>}
 {scene===11&&<>
 {title('Play your music.',71,114)}
 {photo('music',303,248,1314,653,56,58,1.67)}
 {photo('music',303,924,1314,76,0,646,1.027)}
 </>}
 {scene===1&&<>
 {title('Scan it. Find it.',100,124)}
 {photo('found',190,316,1540,661,337,0,2.54)}
 <div style={{...pos(307,786),width:1310,height:104,borderRadius:18,border:'4px solid #ff4356',boxShadow:'0 0 38px #ff435644'}}/>
 </>}
 {scene===2&&<>
 {title('Play the ZIP. Skip the extraction.',83,102)}
 {photo('sel',107,277,740,738,324,30,1.17)}
 {screen('playing',910,277,904)}
 {label('Solstice.zip',912,842,'white',40)}{label('HTTP byte ranges',1485,852)}
 <div style={{...pos(913,930),width:900,height:65,background:'#ffffff15',borderRadius:9,overflow:'hidden'}}>
 {[[0,3],[5084749,5154477],[0,29],[79,643609]].map(([a,b],i)=><div key={i} style={{...pos(a/5154478*900,0),width:(b-a+1)/5154478*900,height:65,background:red}}/>)}</div></>}
 {scene===3&&<>
 {title('Magnet to episode.',72,114)}
 {screen('night',682,278,1134)}
 <svg width="650" height="920">{[0,1,2,3,4].map((i)=>{
 const y=366+i*110;return <g key={i}><path d={'M140 '+y+' C300 '+y+' 288 586 510 586'} stroke="#79daff66" strokeWidth="3" fill="none"/><circle cx={140} cy={y} r="13" fill="#94f4ff"/>{[0,1,2].map(j=>{const u=((t+i*23+j*40)%120)/120;return <rect key={j} x={140+370*u} y={y+(586-y)*u*u*(3-2*u)} width="15" height="12" fill="#7ce4ff"/>})}</g>})}</svg>
 {icon(1,474,535,0)}{label('Solstice.zip',429,669,'white',34)}
 {label('Local test seed  •  Public speeds depend on available peers.',413,976,muted,35)}</>}
 {scene===4&&<>
 {title('Your servers, one player.',86,112)}
 {photo(plex?'pdone':'jdone',96,306,817,548,149,293,1.53)}
 <div style={{...pos(990,324),fontFamily:'Menlo, monospace',fontSize:40,letterSpacing:-1.5}}>
 { (plex?[['GET /library/sections','Plex libraries'],['GET /library/sections/{id}/all','titles']]:[['POST /Users/AuthenticateByName','AccessToken'],['GET /Users/{id}/Items','Items[]']]).map(([req,res])=><div key={req} style={{marginBottom:54}}>{req}<div style={{marginTop:12,color:'#bb93ff'}}>→ {res}</div></div>)}
 {!plex&&<div style={{fontSize:31,color:muted}}>Without a user ID → GET /Items</div>}
 </div>
 {label('Test server  /  Valor Share compatibility mode',98,930,muted,34)}</>}
 {scene===5&&<>
 {title('10-band EQ.',72,116)}
 {photo('eq',157,277,1606,701,87,76,1.37)}
 <div style={{...pos(1103,472),width:651,height:228,border:'4px solid #ffb463',borderRadius:24,boxShadow:'0 0 46px #ff92403a'}}/></>}
 {scene===6&&<>
 {logo(671,195,159)}<div style={{...pos(863,188),fontWeight:790,fontSize:142,letterSpacing:-9}}>Valor</div>
 {title('Free and open source.',454,129)}
 <div style={{...pos(0,649),width:'100%',textAlign:'center',fontSize:54,color:'#dad8e0',letterSpacing:-1.7}}>Windows, macOS, Linux (from source).</div>
 <div style={{...pos(0,852),width:'100%',textAlign:'center',fontSize:62,fontWeight:660,letterSpacing:-2,color:'#ff6575'}}>valorplayer.site</div></>}
 </AbsoluteFill></AbsoluteFill>;
};
export const StoryboardRoot = (()=> <Composition id="Valor45" component={Board} durationInFrames={2700} fps={60} width={1920} height={1080}/>);
export {asset,red,pos,logo,icon,title,label,photo};
