import { Select } from './Select';
import { commands,menuActions,type ActionModes } from '../player/actionModes';
import './PlayerActions.css';

const choices = [{value:'click',label:'Click'},{value:'hover',label:'Hover'}];
export function PlayerActions({value={},onChange}:{value?:ActionModes;onChange:(v:ActionModes)=>void}) {
  return <section className="action-prefs" aria-label="Player actions">
    <div className="action-default">
      <label htmlFor="action-default">Player actions</label>
      <Select id="action-default" value={value.default ?? 'auto'}
        options={[{value:'auto',label:'Menu hover only'},...choices]}
        onChange={v=>onChange({...value,default:v==='auto'?undefined:v as ActionModes['default']})}/>
    </div>
    <p>The volume slider always opens on hover. Other menus follow your preference. Commands run after 0.55 seconds. Touch and keyboard controls still work by tap or press. Browsers may require a click for fullscreen, picture in picture or casting.</p>
    {[['Menus',menuActions],['Playback and shortcuts',commands]].map(([group,actions])=>
      <details key={String(group)} open={group==='Menus'}>
        <summary>{String(group)}</summary>
        <div className="action-list">
          {Object.entries(actions).map(([key,label])=>
            <label key={key}><span>{label}</span>
              <Select aria-label={label} value={value.overrides?.[key as keyof typeof value.overrides] ?? 'inherit'}
                options={[{value:'inherit',label:'Default'},...choices]}
                onChange={v=>onChange({...value,overrides:{...value.overrides,[key]:v==='inherit'?undefined:v}})}/>
            </label>)}
        </div>
      </details>)}
    <button type="button" onClick={()=>onChange({})}>Reset player actions</button>
  </section>
}
