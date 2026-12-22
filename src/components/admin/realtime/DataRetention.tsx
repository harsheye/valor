import React, { useState } from 'react';
import { Database, HardDrive, Clock, Check, Save } from 'lucide-react';

interface DataRetentionConfig {
  rawLogsRetentionDays: number;
  aggregatesRetentionDays: number;
  autoPruneEnabled: boolean;
  estimatedStorageMb: number;
}

interface DataRetentionProps {
  config: DataRetentionConfig;
  onUpdateConfig: (config: Partial<DataRetentionConfig>) => Promise<boolean>;
}

export const DataRetention: React.FC<DataRetentionProps> = ({ config, onUpdateConfig }) => {
  const [rawDays, setRawDays] = useState(config.rawLogsRetentionDays);
  const [aggDays, setAggDays] = useState(config.aggregatesRetentionDays);
  const [autoPrune, setAutoPrune] = useState(config.autoPruneEnabled);
  const [savedSuccess, setSavedSuccess] = useState(false);


  React.useEffect(() => {
    setRawDays(config.rawLogsRetentionDays);
    setAggDays(config.aggregatesRetentionDays);
    setAutoPrune(config.autoPruneEnabled);
  }, [config.rawLogsRetentionDays,config.aggregatesRetentionDays,config.autoPruneEnabled]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const saved = await onUpdateConfig({
      rawLogsRetentionDays: Number(rawDays),
      aggregatesRetentionDays: Number(aggDays),
      autoPruneEnabled: Boolean(autoPrune)
    });
    if (!saved) return;
    setSavedSuccess(true);
    setTimeout(() => setSavedSuccess(false), 3000);
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '20px' }}>
      <div>
        <h2 style={{ margin: 0, fontSize: '1.1rem', color: 'var(--text-1)', fontFamily: 'var(--font-display, Outfit)' }}>
          Data Retention & Storage Management
        </h2>
        <p style={{ margin: '4px 0 0', fontSize: '0.8rem', color: 'var(--text-3)' }}>
          Control telemetry persistence, automated table pruning schedules, and projected database disk footprint.
        </p>
      </div>

      <div style={{
        display: 'grid',
        gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 320px), 1fr))',
        gap: '20px'
      }}>
        {/* Retention Settings Form */}
        <form
          onSubmit={handleSubmit}
          onChange={() => setSavedSuccess(false)}
          className="va-panel" style={{display: 'flex', flexDirection: 'column', gap: '16px'}}
        >
          <h3 style={{ margin: 0, fontSize: '0.95rem', color: 'var(--text-1)' }}>
            Retention Policies
          </h3>

          <label style={{ display: 'flex', flexDirection: 'column', gap: '6px', fontSize: '0.82rem', color: 'var(--text-2)' }}>
            Raw HTTP Traffic Logs Retention:
            <select
              value={rawDays}
              onChange={e => setRawDays(Number(e.target.value))}
              style={{
                background: 'var(--surface-2)',
                border: '1px solid var(--border)',
                color: 'var(--text-1)',
                padding: '8px 10px',
                borderRadius: '6px'
              }}
            >
              <option value={7}>7 Days</option>
              <option value={14}>14 Days</option>
              <option value={30}>30 Days</option>
              <option value={90}>90 Days</option>
              <option value={180}>180 Days</option>
            </select>
          </label>

          <label style={{ display: 'flex', flexDirection: 'column', gap: '6px', fontSize: '0.82rem', color: 'var(--text-2)' }}>
            Aggregated Analytics Rollups Retention:
            <select
              value={aggDays}
              onChange={e => setAggDays(Number(e.target.value))}
              style={{
                background: 'var(--surface-2)',
                border: '1px solid var(--border)',
                color: 'var(--text-1)',
                padding: '8px 10px',
                borderRadius: '6px'
              }}
            >
              <option value={90}>90 Days</option>
              <option value={180}>180 Days</option>
              <option value={365}>365 Days</option>
              <option value={730}>730 Days</option>
            </select>
          </label>

          <label style={{ display: 'flex', alignItems: 'center', gap: '10px', cursor: 'pointer', fontSize: '0.82rem', color: 'var(--text-1)' }}>
            <input
              type="checkbox"
              checked={autoPrune}
              onChange={e => setAutoPrune(e.target.checked)}
              style={{ width: '16px', height: '16px', accentColor: 'var(--accent)' }}
            />
            <span>Delete expired traffic logs and page aggregates nightly</span>
          </label>

          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginTop: '10px' }}>
            {savedSuccess ? (
              <span style={{ fontSize: '0.78rem', color: 'var(--success)', display: 'inline-flex', alignItems: 'center', gap: '4px' }}>
                <Check size={14} /> Saved policy successfully!
              </span>
            ) : <span />}

            <button data-variant="primary"
              type="submit"
              className="va-btn"
            >
              <Save size={14} />
              <span>Save Retention Policy</span>
            </button>
          </div>
        </form>

        {/* Disk & Storage Estimates */}
        <div className="va-panel" style={{display: 'flex', flexDirection: 'column', gap: '14px'}}>
          <h3 style={{ margin: 0, fontSize: '0.95rem', color: 'var(--text-1)' }}>
            Storage and cleanup
          </h3>

          <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: '0.8rem', color: 'var(--text-2)' }}>
              <span>Local SQLite database</span>
              <strong style={{ color: 'var(--accent)' }}>{config.estimatedStorageMb ?? 0} MB</strong>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: '0.8rem', color: 'var(--text-2)' }}>
              <span>Automatic cleanup</span>
              <span>{config.autoPruneEnabled ? 'Enabled' : 'Off'}</span>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: '0.8rem', color: 'var(--text-2)' }}>
              <span>Scheduled time</span>
              <span>03:00 UTC (Daily)</span>
            </div>
          </div>

          <div style={{
            background: 'var(--surface-2)',
            padding: '12px',
            borderRadius: 'var(--radius-sm)',
            fontSize: '0.76rem',
            color: 'var(--text-3)',
            lineHeight: 1.4
          }}>
            This only removes raw traffic logs and aggregated page views. Accounts, playback history, and backups are unaffected.
          </div>
        </div>
      </div>
    </div>
  );
};
