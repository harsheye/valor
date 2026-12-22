import { Dialog } from '../Controls';
import React, { useState, useEffect, useRef } from 'react';
import { 
  Search, 
  Activity, 
  Users, 
  Server, 
  HardDrive, 
  Shield, 
  BarChart3, 
  Radio, 
  Globe, 
  AlertTriangle, 
  Lock, 
  Film, 
  Layers, 
  Wrench, 
  Database,
  ArrowRight
} from 'lucide-react';

interface CommandItem {
  id: string;
  category: string;
  label: string;
  sublabel?: string;
  icon: React.ReactNode;
  action: () => void;
}

interface CommandPaletteProps {
  isOpen: boolean;
  onClose: () => void;
  onNavigateTab: (tabId: string) => void;
  devices: any[];
  sessions: any[];
  onTriggerSeed?: () => void;
  onSignOutEverywhere?: () => void;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({
  isOpen,
  onClose,
  onNavigateTab,
  devices,
  sessions,
  onTriggerSeed,
  onSignOutEverywhere
}) => {
  const [query, setQuery] = useState('');
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (isOpen) {
      setQuery('');
      setSelectedIndex(0);
      setTimeout(() => inputRef.current?.focus(), 50);
    }
  }, [isOpen]);

  // Global Ctrl+K / Cmd+K shortcut
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        if (isOpen) onClose();
      } else if (e.key === 'Escape' && isOpen) {
        onClose();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, onClose]);

  const commandItems: CommandItem[] = [
    // Tabs Navigation
    { id: 'tab-overview', category: 'Navigation', label: 'Overview Dashboard', sublabel: 'Metrics & health', icon: <Activity size={16} />, action: () => onNavigateTab('overview') },
    { id: 'tab-traffic', category: 'Navigation', label: 'Traffic Feed', sublabel: 'Live stream & requests', icon: <Layers size={16} />, action: () => onNavigateTab('traffic') },
    { id: 'tab-devices', category: 'Navigation', label: 'Visitors & Devices', sublabel: 'Device intelligence', icon: <Users size={16} />, action: () => onNavigateTab('devices') },
    { id: 'tab-sessions', category: 'Navigation', label: 'Open Sessions', sublabel: 'Live streams & message viewer', icon: <Radio size={16} />, action: () => onNavigateTab('sessions') },
    { id:'tab-proxy', category:'Navigation', label:'Reverse proxy', sublabel:'Client IP and referral settings', icon:<Radio size={16}/>, action:()=>onNavigateTab('proxy') },
    { id:'tab-reports', category:'Navigation', label:'Activity reports', sublabel:'Bandwidth, browsers and requests', icon:<Radio size={16}/>, action:()=>onNavigateTab('reports') },
    { id: 'tab-webhooks', category: 'Navigation', label: 'Webhooks & Outbound', sublabel: 'Deliveries, retries & endpoints', icon: <Radio size={16} />, action: () => onNavigateTab('webhooks') },
    { id: 'tab-thirdparty', category: 'Navigation', label: '3rd-Party APIs', sublabel: 'Trakt, TMDB, VLR.gg quotas', icon: <Globe size={16} />, action: () => onNavigateTab('thirdparty') },
    { id: 'tab-users', category: 'Navigation', label: 'Registered Accounts', sublabel: 'Profiles & roles', icon: <Shield size={16} />, action: () => onNavigateTab('users') },
    { id: 'tab-alerts', category: 'Navigation', label: 'Alert Rules & Notifications', sublabel: 'Cooldowns & severity', icon: <AlertTriangle size={16} />, action: () => onNavigateTab('alerts') },
    { id: 'tab-security', category: 'Navigation', label: 'Security & Access Control', sublabel: 'Block list & sessions', icon: <Lock size={16} />, action: () => onNavigateTab('security') },
    { id: 'tab-playback', category: 'Navigation', label: 'Playback Quality', sublabel: 'Bitrate, buffering & startup', icon: <Film size={16} />, action: () => onNavigateTab('playback') },
    { id: 'tab-content', category: 'Navigation', label: 'Content Insights', sublabel: 'Top titles & retention cohorts', icon: <BarChart3 size={16} />, action: () => onNavigateTab('content') },
    { id: 'tab-geo', category: 'Navigation', label: 'Geography & Traffic', sublabel: 'Countries & cities', icon: <Globe size={16} />, action: () => onNavigateTab('geo') },
    { id: 'tab-errors', category: 'Navigation', label: 'Error Tracking', sublabel: 'Grouped fingerprints', icon: <AlertTriangle size={16} />, action: () => onNavigateTab('errors') },
    { id: 'tab-infra', category: 'Navigation', label: 'Infrastructure Health', sublabel: 'Postgres & Redis metrics', icon: <Server size={16} />, action: () => onNavigateTab('infra') },
    { id: 'tab-audit', category: 'Navigation', label: 'Audit Log', sublabel: 'Admin actions history', icon: <Shield size={16} />, action: () => onNavigateTab('audit') },
    { id: 'tab-embeds', category: 'Navigation', label: 'Embed providers', icon: <Film size={16} />, action: () => onNavigateTab('embeds') },
    { id: 'tab-system', category: 'Navigation', label: 'System & Retention', sublabel: 'Maintenance & data policy', icon: <Wrench size={16} />, action: () => onNavigateTab('system') },

    // Quick Actions
    ...(onTriggerSeed ? [{ id: 'act-seed', category: 'Quick Actions', label: '⚡ Seed Realistic Demo Events', sublabel: 'Generate live event wave', icon: <Activity size={16} color="var(--accent)" />, action: onTriggerSeed }] : []),
    ...(onSignOutEverywhere ? [{ id: 'act-signout', category: 'Quick Actions', label: 'Sign Out Everywhere', sublabel: 'Revoke all admin sessions', icon: <Lock size={16} color="var(--danger)" />, action: onSignOutEverywhere }] : [])
  ];

  // Append recent devices and sessions matching query
  if (query.trim()) {
    devices.slice(0, 5).forEach((d: any) => {
      commandItems.push({
        id: `dev-${d.deviceId}`,
        category: 'Devices',
        label: `Device: ${d.device || 'Desktop'} (${d.lastIp || d.deviceId})`,
        sublabel: `${d.city || ''} ${d.country || ''}`,
        icon: <Users size={16} />,
        action: () => onNavigateTab('devices')
      });
    });

    sessions.slice(0, 5).forEach((s: any) => {
      commandItems.push({
        id: `sess-${s.sessionId}`,
        category: 'Live Sessions',
        label: `Stream: ${s.title || s.sessionId}`,
        sublabel: `${s.profileName || 'Viewer'} on ${s.device || 'Screen'}`,
        icon: <Radio size={16} />,
        action: () => onNavigateTab('sessions')
      });
    });
  }

  const filteredItems = commandItems.filter(item => {
    if (!query.trim()) return item.category === 'Navigation' || item.category === 'Quick Actions';
    const q = query.toLowerCase();
    return (
      item.label.toLowerCase().includes(q) ||
      (item.sublabel && item.sublabel.toLowerCase().includes(q)) ||
      item.category.toLowerCase().includes(q)
    );
  });

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setSelectedIndex(prev => (prev + 1) % Math.max(filteredItems.length, 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setSelectedIndex(prev => (prev - 1 + filteredItems.length) % Math.max(filteredItems.length, 1));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (filteredItems[selectedIndex]) {
        filteredItems[selectedIndex].action();
        onClose();
      }
    }
  };

  if (!isOpen) return null;

  return (
    <Dialog label="Search workspace" onDismiss={onClose} backdropClose>
      <div
        onClick={e => e.stopPropagation()}
        className="va-panel va-flush" style={{width: '580px', maxWidth: '92vw', overflow: 'hidden', display: 'flex', flexDirection: 'column', animation: 'fadeInRise 0.2s ease'}}
      >
        {/* Search Input Bar */}
        <div style={{
          display: 'flex',
          alignItems: 'center',
          gap: '10px',
          padding: '14px 18px',
          borderBottom: '1px solid var(--border)',
          background: 'var(--surface-2)'
        }}>
          <Search size={18} color="var(--accent)" />
          <input aria-label="Search tabs, devices, sessions, settings (or type a command)…"
            ref={inputRef}
            type="text"
            placeholder="Search tabs, devices, sessions, settings (or type a command)…"
            value={query}
            onChange={e => {
              setQuery(e.target.value);
              setSelectedIndex(0);
            }}
            onKeyDown={handleKeyDown}
            style={{
              flex: 1,
              background: 'transparent',
              border: 'none',
              outline: 'none',
              color: 'var(--text-1)',
              fontSize: '0.95rem',
              fontFamily: 'inherit'
            }}
          />
          <kbd style={{
            background: 'var(--surface-3)',
            border: '1px solid var(--border)',
            borderRadius: '4px',
            padding: '2px 6px',
            fontSize: '0.72rem',
            color: 'var(--text-3)'
          }}>
            ESC
          </kbd>
        </div>

        {/* Results List */}
        <div style={{ maxHeight: '360px', overflowY: 'auto', padding: '6px' }}>
          {filteredItems.length === 0 ? (
            <div style={{ padding: '24px 16px', textAlign: 'center', color: 'var(--text-3)', fontSize: '0.84rem' }}>
              No matching commands or entities found for "{query}"
            </div>
          ) : (
            filteredItems.map((item, idx) => {
              const isSelected = idx === selectedIndex;
              return (
                <div
                  key={item.id}
                  onClick={() => {
                    item.action();
                    onClose();
                  }}
                  onMouseEnter={() => setSelectedIndex(idx)}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    padding: '9px 12px',
                    borderRadius: 'var(--radius-sm)',
                    cursor: 'pointer',
                    background: isSelected ? 'var(--accent-soft)' : 'transparent',
                    border: isSelected ? '1px solid var(--accent)' : '1px solid transparent'
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
                    <span style={{ color: isSelected ? 'var(--accent)' : 'var(--text-2)' }}>
                      {item.icon}
                    </span>
                    <div style={{ display: 'flex', flexDirection: 'column' }}>
                      <span style={{ fontSize: '0.84rem', fontWeight: 600, color: 'var(--text-1)' }}>
                        {item.label}
                      </span>
                      {item.sublabel && (
                        <span style={{ fontSize: '0.72rem', color: 'var(--text-3)' }}>
                          {item.sublabel}
                        </span>
                      )}
                    </div>
                  </div>

                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                    <span style={{
                      fontSize: '0.68rem',
                      color: 'var(--text-3)',
                      background: 'var(--surface-3)',
                      padding: '2px 6px',
                      borderRadius: '4px'
                    }}>
                      {item.category}
                    </span>
                    {isSelected && <ArrowRight size={14} color="var(--accent)" />}
                  </div>
                </div>
              );
            })
          )}
        </div>

        {/* Footer shortcuts */}
        <div style={{
          padding: '8px 16px',
          background: 'var(--surface-2)',
          borderTop: '1px solid var(--border)',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          fontSize: '0.72rem',
          color: 'var(--text-3)'
        }}>
          <div style={{ display: 'flex', gap: '12px' }}>
            <span><kbd>↑↓</kbd> to navigate</span>
            <span><kbd>↵</kbd> to select</span>
            <span><kbd>ESC</kbd> to close</span>
          </div>
          <span>Valor Command Palette</span>
        </div>
      </div>
    </Dialog>
  );
};
