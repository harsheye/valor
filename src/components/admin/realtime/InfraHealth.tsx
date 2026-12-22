import React from 'react';
import { Server, Database, HardDrive, Cpu, Activity, AlertTriangle, CheckCircle2, Clock } from 'lucide-react';

interface InfraHealthProps {
  infra: {
    postgres: any;
    redis: any;

    system: any;
  };
  incidentTimeline: any[];
}

export const InfraHealth: React.FC<InfraHealthProps> = ({ infra, incidentTimeline }) => {
  const { postgres, redis, system } = infra;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '24px' }}>
      <div className="va-services">
        {[
          { name: 'Redis', status: redis.status, rows: [
            ['Database keys', redis.totalKeys], ['Clients', redis.clients],
            ['Memory (MiB)', redis.memoryUsedMb], ['Peak (MiB)', redis.memoryPeakMb],
            ['Hit rate (%)', redis.hitRatioPct], ['Read time (ms)', redis.latencyMs]
          ] },
          { name: 'PostgreSQL', status: postgres.status, rows: [
            ['Pool connections', postgres.connections], ['Query time (ms)', postgres.latencyMs]
          ] },
          { name: 'Application', status: system.nodeVersion, rows: [
            ['Uptime (s)', system.uptimeSeconds], ['Memory (MiB)', system.memoryUsageMb]
          ] }
        ].map(service => <section key={service.name}>
          <h3>{service.name} <small>{service.status ?? 'Unknown'}</small></h3>
          {service.rows.map(([label, value]) => <p key={label}>{label}<b>{value ?? '—'}</b></p>)}
          {service.name === 'Redis' && ['localhost','127.0.0.1','[::1]'].includes(location.hostname) &&
            <a href="http://127.0.0.1:5540" target="_blank" rel="noreferrer">Open RedisInsight ↗</a>}
        </section>)}
      </div>

      {/* Automated Incident Timeline */}
      <div className="va-panel" style={{display: 'flex', flexDirection: 'column', gap: '14px'}}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
          <Clock size={18} color="var(--accent)" />
          <h3 style={{ margin: 0, fontSize: '0.95rem', color: 'var(--text-1)', fontFamily: 'var(--font-display, Outfit)' }}>
            Incident Timeline & Outage History
          </h3>
        </div>
        <p style={{ margin: 0, fontSize: '0.78rem', color: 'var(--text-3)' }}>
          Incidents generated automatically from high-severity alert rule triggers.
        </p>

        {incidentTimeline.length === 0 ? (
          <div style={{ padding: '24px 14px', textAlign: 'center', color: 'var(--text-3)', fontSize: '0.82rem' }}>
            <CheckCircle2 size={24} color="var(--success)" style={{ margin: '0 auto 8px', display: 'block' }} />
            No incidents recorded in this session.
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
            {incidentTimeline.map(inc => {
              const isCrit = inc.severity === 'critical';
              const col = isCrit ? 'var(--danger)' : 'var(--warning)';

              return (
                <div
                  key={inc.id}
                  style={{
                    display: 'flex',
                    alignItems: 'flex-start',
                    gap: '12px',
                    padding: '12px',
                    background: 'var(--surface-2)',
                    borderRadius: 'var(--radius-sm)',
                    borderLeft: `4px solid ${col}`
                  }}
                >
                  <AlertTriangle size={16} color={col} style={{ marginTop: '2px' }} />
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '4px', flex: 1 }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                      <span style={{ fontWeight: 700, fontSize: '0.84rem', color: 'var(--text-1)' }}>
                        {inc.title}
                      </span>
                      <span style={{ fontSize: '0.72rem', color: 'var(--text-3)' }}>
                        {new Date(inc.timestamp).toLocaleString()}
                      </span>
                    </div>
                    <p style={{ margin: 0, fontSize: '0.76rem', color: 'var(--text-2)' }}>
                      {inc.description}
                    </p>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
};
