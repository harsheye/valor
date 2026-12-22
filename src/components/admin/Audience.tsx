import { memo, useEffect, useState } from 'react';
import { ArrowUpRight, ArrowDownUp, Globe, Monitor, Radio, Server, Layers, Activity, Users, Check, Compass, ChevronRight, TriangleAlert } from 'lucide-react';
import './Audience.css';
import {Button} from './Controls';

type ProxyConfig = {header:string; proxies:string[]; location:boolean; keepHost:boolean};
type Tick = {time:number; requests:number; Website:number; Embed:number};
type Row = {name:string; count:number};
type Snapshot = {groups:Record<string,Row[]>; ticks:Tick[]; metrics:Record<string,number>; proxy:ProxyConfig; clientIp:string};
type Props = {token:string; mode:string; live:string; refresh:boolean; navigate:(id:string)=>void};
const count = (n:number) => Number(n || 0).toLocaleString();
const compact = new Intl.NumberFormat(undefined,{notation:'compact',maximumFractionDigits:1});

function Breakdown({title,rows,total}:{title:string;rows:Row[];total:number}) {
  return <section className="au-card"><h3>{title}</h3>
    {rows.length ? rows.slice(0,5).map(({name,count:n}) =>
      <div className="au-row" key={name}>
        <div><span>{name}</span><b>{count(n)} <small>{Math.round(100*n/Math.max(total,1))}%</small></b></div>
        <div className="au-track"><i style={{width:100*n/Math.max(total,1)+'%'}}/></div>
      </div>) : <p>No page loads recorded yet.</p>}
  </section>
}

function ProxyPanel({data,token,reload}:{data:Snapshot;token:string;reload:()=>void}) {
  const [cfg,set] = useState(data.proxy);
  const [addresses,edit] = useState(cfg.proxies.join(', '));
  const [status,report] = useState('');
  const [saving,busy] = useState(false);
  return <form className="au-card au-config" onChange={()=>report('')} onSubmit={async event=>{
    event.preventDefault(); busy(true);
    try {
      const res=await fetch('/api/admin/system/proxy',{method:'POST',headers:{'Content-Type':'application/json','x-admin-token':token},
        body:JSON.stringify({...cfg,proxies:addresses.trim().split(/[,\s]+/).filter(Boolean)})});
      const json=await res.json();
      if (!res.ok || !json.config) throw Error(json.error || 'Unable to save');
      set(json.config); report('Saved. New requests use this configuration.'); reload();
    } catch(e){report(e instanceof Error ? e.message : 'Could not save');} finally {busy(false);}
  }}>
    <h3><Server size={18}/> Reverse proxy</h3>
    <p>Current client address <strong>{data.clientIp}</strong> · {data.proxy.header === 'socket' ? 'Direct connection' : data.proxy.header}</p>
    <div className="au-pair">
      <label>Client IP source<select value={cfg.header} onChange={e=>set({...cfg,header:e.target.value})}>
        <option value="socket">Direct connection</option><option value="x-forwarded-for">X-Forwarded-For</option>
        <option value="x-real-ip">X-Real-IP</option><option value="cf-connecting-ip">CF-Connecting-IP</option>
      </select></label>
      <label>Trusted proxy IPs<input value={addresses} disabled={cfg.header==='socket'} placeholder="Comma-separated IP addresses" onChange={e=>edit(e.target.value)}/></label>
    </div>
    <p>Choose a header only if your upstream proxy sets it. Enter the exact IPs of your own proxies. Other connections use their network address.</p>
    <label><input type="checkbox" checked={cfg.location} onChange={e=>set({...cfg,location:e.target.checked})}/> Estimate country and city locally from public IPs</label>
    <label><input type="checkbox" checked={cfg.keepHost} onChange={e=>set({...cfg,keepHost:e.target.checked})}/> Record external referring sites without paths or query strings</label>
    <div className="au-line"><Button type="submit" variant="primary" className="au-save" disabled={saving}><Check size={16}/>{saving?'Saving…':'Save settings'}</Button><span role="status">{status}</span></div>
  </form>
}

export const Audience = memo(function Audience({token,mode,live,refresh,navigate}:Props) {
  const [hours,range]=useState(24);
  const [version,bump]=useState(0);
  const [data,set]=useState<Snapshot>();
  const [error,fail]=useState('');
  const [traffic,viewTraffic]=useState(true);
  const [hover,focus]=useState<number|null>(null);
  useEffect(()=>{
    const abort=new AbortController();
    let pending=false;
    const load=async()=>{
      if(pending || document.hidden) return;
      pending=true;
      try {
        const res=await fetch('/api/admin/audience?hours='+hours,{headers:{'x-admin-token':token},signal:abort.signal});
        if(!res.ok) throw Error(res.status===401?'Please sign in again.':'Could not load audience data.');
        set(await res.json());fail('');
      } catch(e){if(!abort.signal.aborted) fail(String(e));} finally{pending=false;}
    };
    void load();
    const timer=setInterval(load,15000);
    document.addEventListener('visibilitychange',load);
    return ()=>{abort.abort();clearInterval(timer);document.removeEventListener('visibilitychange',load)};
  },[hours,token,version,refresh]);
  if(error) return <div role="alert">{error} <button onClick={()=>bump(v=>v+1)}>Retry</button></div>;
  if(!data || data.ticks.length!==hours) return <div className="au-loading" role="status">Loading audience…</div>;
  const {metrics:m,groups:g,ticks}=data;
  const website=g.source.find(r=>r.name==='Website')?.count||0;
  const embeds=g.source.find(r=>r.name==='Embed')?.count||0;
  const total=website+embeds;
  const share=total ? Math.round(website*100/total) : 0;
  const step=hours===24?1:24;
  const bars:Tick[]=[];
  ticks.forEach((t,i)=>{
    if(traffic) t={...t,Website:t.requests,Embed:0};
    if(i%step===0) bars.push({...t});
    else {bars[bars.length-1].Website+=t.Website;bars[bars.length-1].Embed+=t.Embed;}
  });
  const peak=Math.max(1,...bars.map(t=>t.Website+t.Embed));
  const ceiling = peak<4 ? peak : Math.ceil(peak/4)*4;
  const series = (key:'Website'|'Embed') => bars.map((t,i)=>{
    const x = (i+.5)*100/bars.length;
    const y = 100 - t[key]*100/ceiling;
    return x+','+y;
  }).join(' ');
  const label=(t:Tick)=>new Date(t.time).toLocaleString(undefined,step===1?{hour:'numeric',minute:'2-digit'}:{month:'short',day:'numeric'});
  const active=hover===null?null:bars[hover];
  const groups=[['device','Device type'],['os','Operating system'],['browser','Browser'],['country','Country'],['city','City'],['host','Referring site']];
  return <div className="au">
    {mode==='proxy' && <ProxyPanel data={data} token={token} reload={()=>bump(v=>v+1)}/>}
    <div className="au-line">
      <span className="au-state"><Radio size={15}/>{live==='live'?'Live':live} <small>· Updates every 15 seconds</small></span>
      <div className="au-range">{[[24,'24H'],[168,'7D'],[720,'30D']].map(([n,title])=><button key={n} aria-pressed={hours===n} onClick={()=>{range(Number(n));focus(null)}}>{title}</button>)}</div>
    </div>
    {mode==='overview' && <div className="au-kpis">
      {[
        {title:'Page views',value:count(total),Icon:Layers,tab:'geo'},
        {title:'Sessions',value:count(m.sessions),Icon:Users,tab:'sessions'},
        {title:'Requests',value:count(m.total),Icon:ArrowDownUp,tab:'traffic'},
        {title:'HTTP errors',value:count(m.errors),Icon:TriangleAlert,tab:'errorsOnly'}
      ].map(({title,value,Icon,tab})=><button className="au-card" key={title} onClick={()=>navigate(tab)}>
        <div><Icon size={17} />{title}<ArrowUpRight size={15}/></div><strong>{value}</strong>
      </button>)}</div>}
    <div className="au-pair au-summary">
      <section className="au-card">
        <div className="au-line"><h3><Activity size={17}/> Activity</h3><div className="au-range">
          <button aria-pressed={traffic} onClick={()=>viewTraffic(true)}>Requests</button>
          <button aria-pressed={!traffic} onClick={()=>viewTraffic(false)}>Views</button></div></div>
        <div className="au-key">{traffic ? <><i/>{active?label(active)+' · '+count(active.Website)+' requests':step===1?'Requests per hour':'Requests per 24 hours'}</> : active?<>{label(active)} · {count(active.Website)} website · {count(active.Embed)} embeds</>:<><i/>Website <i/>Embed</>}</div>
        <div className="au-graph">
          <div className="au-axis" aria-hidden>{Array.from({length:Math.min(4,ceiling)+1},(_,i)=>
            <span key={i}>{compact.format(ceiling-i*ceiling/Math.min(4,ceiling))}</span>)}</div>
          <div className="au-plot" style={{'--interval':100/Math.min(4,ceiling)+'%'} as React.CSSProperties} onMouseLeave={()=>focus(null)}>
            <svg aria-hidden="true" viewBox="0 0 100 100" preserveAspectRatio="none">
              {traffic && <polygon points={'0,100 '+series('Website')+' 100,100'} fill="var(--series)" opacity=".08"/>}
              {(['Website','Embed'] as const).slice(0,traffic?1:2).map(key=>
                <polyline key={key} points={series(key)} fill="none" vectorEffect="non-scaling-stroke" strokeWidth="2.25" strokeLinejoin="round" stroke={key==='Website'?'var(--series)':'var(--series-alt)'} strokeDasharray={key==='Embed'?'5 3':undefined}/>)}
            </svg>
          {bars.map((t,i)=><button key={t.time} aria-label={label(t)+(traffic?' · Requests '+t.Website:' · Website '+t.Website+' · Embed '+t.Embed)} onFocus={()=>focus(i)} onBlur={()=>focus(null)} onMouseEnter={()=>focus(i)} onClick={()=>focus(i)}>
            {(active===t || t.Website>0) && <i style={{bottom:t.Website*100/ceiling+'%'}}/>}
            {!traffic && (active===t || t.Embed>0) && <i className="au-embed" style={{bottom:t.Embed*100/ceiling+'%'}}/>}
          </button>)}
          {!(traffic?Number(m.total):total) && <span>Waiting for activity</span>}
        </div></div>
        <div className="au-line au-time"><small>{label(bars[0])}</small><small>{label(bars[Math.floor(bars.length/2)])}</small><small>Now</small></div>
      </section>
      <section className="au-card"><h3><Compass size={17}/> Entry source</h3>
        <div className="au-ring" style={{background:total?'conic-gradient(var(--series) '+share+'%, var(--series-alt) 0)':'var(--border)'}}><span><b>{count(total)}</b>views</span></div>
        <div className="au-source"><i/>Website <b>{count(website)}</b><small>{total?share+'%':'—'}</small></div>
        <div className="au-source"><i/>Embed <b>{count(embeds)}</b><small>{total?100-share+'%':'—'}</small></div>
      </section>
    </div>
    <div className="au-line"><h3><Monitor size={17}/> Platform breakdown</h3>{mode==='overview'&&<button onClick={()=>navigate('geo')}>Locations <ChevronRight size={14}/></button>}</div>
    <div className="au-groups">{groups.slice(0,mode==='overview'?3:6).map(([key,title])=><Breakdown key={key} rows={g[key]} title={title} total={total}/>)}</div>
    <p><Globe size={13}/> Website includes direct and referred visits. Embed includes frames and player embed routes. Page counts start at installation. Locations are approximate.</p>
  </div>
})
