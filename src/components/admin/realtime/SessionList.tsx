import { Dialog } from '../Controls';
import React, { useState } from 'react';
import { Radio, Send, Power, Monitor, Laptop, Smartphone, Tablet, Film, Clock, Users, X, Check } from 'lucide-react';

export interface PlaybackSession {
  sessionId: string;
  userId: string;
  profileName: string;
  deviceId?: string;
  device: string;
  browser: string;
  os: string;
  ip: string;
  country?: string;
  countryCode?: string;
  city?: string;
  title: string;
  positionSeconds: number;
  durationSeconds: number;
  quality: string;
  bitrateKbps: number;
  startupTimeMs: number;
  bufferingRatioPct: number;
  status: 'streaming' | 'idle' | 'paused';
  startedAt: string;
}

interface SessionListProps {
  token: string;
  sessions: (PlaybackSession | any)[];
  onSendMessage: (sessionId: string, message: string) => Promise<void>;
  onTerminateSession: (sessionId: string, reason: string) => Promise<void>;
}

export const SessionList: React.FC<SessionListProps> = ({
  token, sessions,
  onSendMessage,
  onTerminateSession
}) => {
  const [selectedSessionForMessage, setSelectedSessionForMessage] = useState<PlaybackSession | null>(null);
  const [messageText, setMessageText] = useState('');
  const [terminatingSessionId, setTerminatingSessionId] = useState<string | null>(null);
  const [terminationReason, setTerminationReason] = useState('Administrative action');
  const [concurrentLimit, setConcurrentLimit] = useState<number>();
  const [feedback, setFeedback] = useState('');
  const [saving, setSaving] = useState(false);
  React.useEffect(()=>{
    let active=true;
    fetch('/api/admin/viewers',{headers:{'x-admin-token':token}}).then(async res=>{
      if (!res.ok) throw Error();
      const {limit}=await res.json();
      if (active) setConcurrentLimit(limit);
    }).catch(()=>setFeedback('Could not load limit'));
    return ()=>{active=false};
  },[token]);
  const changeLimit=async(limit:number)=>{
    setSaving(true);
    try {
      const res=await fetch('/api/admin/viewers',{method:'POST',headers:{'Content-Type':'application/json','x-admin-token':token},body:JSON.stringify({limit})});
      if(!res.ok) throw Error();
      setConcurrentLimit((await res.json()).limit);
      setFeedback('Saved');
    } catch {setFeedback('Could not update limit');}
    finally {setSaving(false);}
  };

  const handleSendMessage = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedSessionForMessage || !messageText.trim()) return;
    await onSendMessage(selectedSessionForMessage.sessionId, messageText.trim());
    setMessageText('');
    setSelectedSessionForMessage(null);
  };

  const handleConfirmTerminate = async () => {
    if (!terminatingSessionId) return;
    await onTerminateSession(terminatingSessionId, terminationReason);
    setTerminatingSessionId(null);
  };

  const formatTime = (secs: number) => {
    const m = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return `${m}:${s < 10 ? '0' : ''}${s}`;
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '20px' }}>
      {/* Top Banner & Concurrent Stream Limiter */}
      <div className="va-panel" style={{display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', padding: '14px 18px', gap: '12px'}}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
          <Radio size={20} color="var(--accent)" className="spin-slow" />
          <div>
            <h3 style={{ margin: 0, fontSize: '0.95rem', color: 'var(--text-1)' }}>
              Live Open Sessions ({sessions.length} Active Streamers)
            </h3>
            <span style={{ fontSize: '0.78rem', color: 'var(--text-3)' }}>
              Player updates arrive every 10 seconds. Limits apply to signed-in accounts.
            </span>
          </div>
        </div>

        {/* Concurrent Streams Control */}
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', fontSize: '0.8rem', color: 'var(--text-2)' }}>
          <span>Max Streams / Account:</span>
          <select
            disabled={saving || !concurrentLimit}
            value={concurrentLimit ?? 999}
            onChange={e => void changeLimit(Number(e.target.value))}
            style={{
              background: 'var(--surface-2)',
              border: '1px solid var(--border)',
              color: 'var(--text-1)',
              padding: '4px 8px',
              borderRadius: '6px',
              fontSize: '0.8rem'
            }}
          >
            <option value={1}>1 stream (Strict)</option>
            <option value={2}>2 streams (Standard)</option>
            <option value={4}>4 streams (Family / VIP)</option>
            <option value={999}>Unlimited</option>
          </select><span role="status">{feedback}</span>
        </div>
      </div>

      {/* Sessions Grid */}
      <div style={{
        display: 'grid',
        gridTemplateColumns: 'repeat(auto-fill, minmax(min(100%, 340px), 1fr))',
        gap: '16px'
      }}>
        {sessions.length === 0 ? (
          <div className="va-panel" style={{gridColumn: '1 / -1', padding: '3rem 1.5rem', textAlign: 'center', color: 'var(--text-3)'}}>
            <Radio size={28} style={{ opacity: 0.3, marginBottom: '8px' }} />
            <h4 style={{ margin: '0 0 4px', color: 'var(--text-1)', fontSize: '0.95rem' }}>No Active Streaming Sessions</h4>
            <p style={{ margin: 0, fontSize: '0.8rem' }}>When users play video streams through Valor, their live sessions and playback telemetry will appear here in real time.</p>
          </div>
        ) : (
          sessions.map(s => {
          const progressPct = s.durationSeconds > 0 ? (s.positionSeconds / s.durationSeconds) * 100 : 0;

          return (
            <div
              key={s.sessionId}
              className="va-panel" style={{padding: '16px', display: 'flex', flexDirection: 'column', gap: '12px'}}
            >
              {/* Card Header */}
              <div style={{ display: 'flex', alignItems: 'flex-start', justifyContent: 'space-between', gap: '8px' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                  <Film size={18} color="var(--accent)" />
                  <div>
                    <h4 style={{ margin: 0, fontSize: '0.88rem', color: 'var(--text-1)' }}>
                      {s.title}
                    </h4>
                    <span style={{ fontSize: '0.74rem', color: 'var(--text-3)' }}>
                      {s.profileName} • {s.device} ({s.browser})
                    </span>
                  </div>
                </div>

                <span style={{
                  background: 'rgba(134, 205, 166, 0.15)',
                  color: 'var(--success)',
                  padding: '2px 8px',
                  borderRadius: '999px',
                  fontSize: '0.72rem',
                  fontWeight: 700
                }}>
                  {s.quality}
                </span>
              </div>

              {/* Progress bar */}
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: '0.72rem', color: 'var(--text-3)', marginBottom: '4px' }}>
                  <span>{formatTime(s.positionSeconds)}</span>
                  <span>{formatTime(s.durationSeconds)} ({progressPct.toFixed(0)}%)</span>
                </div>
                <div style={{ height: '4px', background: 'var(--surface-3)', borderRadius: '2px', overflow: 'hidden' }}>
                  <div style={{ width: `${progressPct}%`, height: '100%', background: 'var(--accent)' }} />
                </div>
              </div>

              {/* Quality & Metrics stats */}
              <div style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(3, 1fr)',
                gap: '6px',
                background: 'var(--surface-2)',
                padding: '8px',
                borderRadius: 'var(--radius-sm)',
                fontSize: '0.74rem'
              }}>
                <div>
                  <span style={{ color: 'var(--text-3)', display: 'block' }}>Bitrate</span>
                  <span style={{ fontWeight: 600, color: 'var(--text-1)' }}>{s.bitrateKbps ? (s.bitrateKbps / 1000).toFixed(1)+' Mbps':'—'}</span>
                </div>
                <div>
                  <span style={{ color: 'var(--text-3)', display: 'block' }}>Startup</span>
                  <span style={{ fontWeight: 600, color: 'var(--text-1)' }}>{s.startupTimeMs} ms</span>
                </div>
                <div>
                  <span style={{ color: 'var(--text-3)', display: 'block' }}>Buffering</span>
                  <span style={{ fontWeight: 600, color: s.bufferingRatioPct > 0.5 ? 'var(--danger)' : 'var(--text-1)' }}>
                    {s.bufferingRatioPct}%
                  </span>
                </div>
              </div>

              {/* Geo & IP */}
              <div style={{ fontSize: '0.72rem', color: 'var(--text-3)' }}>
                 {s.deviceId && <div style={{overflowWrap:'anywhere'}}>Device <code>{s.deviceId}</code></div>}
                IP: <code>{s.ip}</code> {s.city ? `(${s.city}, ${s.country})` : ''}
              </div>

              {/* Action Buttons */}
              <div style={{ display: 'flex', gap: '8px', marginTop: 'auto', paddingTop: '6px' }}>
                <button data-variant="outline"
                  onClick={() => setSelectedSessionForMessage(s)}
                  className="va-btn" style={{flex: 1}}
                >
                  <Send size={13} />
                  <span>Send Message</span>
                </button>

                <button
                  onClick={() => setTerminatingSessionId(s.sessionId)}
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    gap: '6px',
                    background: 'rgba(236, 143, 149, 0.1)',
                    color: 'var(--danger)',
                    border: '1px solid var(--danger)',
                    borderRadius: 'var(--radius-sm)',
                    padding: '6px 10px',
                    fontSize: '0.76rem',
                    fontWeight: 600,
                    cursor: 'pointer'
                  }}
                >
                  <Power size={13} />
                  <span>End Stream</span>
                </button>
              </div>
            </div>
          );
        }))}
      </div>

      {/* Send In-Stream Message Modal */}
      {selectedSessionForMessage && (
        <Dialog label="Send session message" onDismiss={() => setSelectedSessionForMessage(null)}>
          <form
            onSubmit={handleSendMessage}
            className="va-panel" style={{width: '440px', maxWidth: '92vw', display: 'flex', flexDirection: 'column', gap: '14px'}}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <h3 style={{ margin: 0, color: 'var(--text-1)', fontSize: '1rem' }}>
                Broadcast Message to Viewer
              </h3>
              <button aria-label="Close" title="Close"
                type="button"
                onClick={() => setSelectedSessionForMessage(null)}
                style={{ background: 'transparent', border: 'none', color: 'var(--text-3)', cursor: 'pointer' }}
              >
                <X size={18} />
              </button>
            </div>

            <p style={{ margin: 0, fontSize: '0.8rem', color: 'var(--text-2)' }}>
              Send an overlay toast message to <strong>{selectedSessionForMessage.profileName}</strong> watching <em>{selectedSessionForMessage.title}</em>.
            </p>

            <textarea aria-label="e.g. Platform update: scheduled stream maintenance in 10 minutes."
              required
              rows={3}
              placeholder="e.g. Platform update: scheduled stream maintenance in 10 minutes."
              value={messageText}
              onChange={e => setMessageText(e.target.value)}
              style={{
                background: 'var(--surface-2)',
                border: '1px solid var(--border)',
                color: 'var(--text-1)',
                padding: '10px',
                borderRadius: '6px',
                fontSize: '0.84rem',
                resize: 'none'
              }}
            />

            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px' }}>
              <button data-variant="outline"
                type="button"
                onClick={() => setSelectedSessionForMessage(null)}
                className="va-btn"
              >
                Cancel
              </button>
              <button data-variant="primary"
                type="submit"
                className="va-btn"
              >
                Send Message
              </button>
            </div>
          </form>
        </Dialog>
      )}

      {/* Confirm Termination Modal */}
      {terminatingSessionId && (
        <Dialog label="Terminate session" onDismiss={() => setTerminatingSessionId(null)}>
          <div style={{
            width: '420px',
            maxWidth: '92vw',
            background: 'var(--surface-1)',
            border: '1px solid var(--danger)',
            borderRadius: 'var(--radius-md)',
            padding: '20px',
            display: 'flex',
            flexDirection: 'column',
            gap: '12px'
          }}>
            <h3 style={{ margin: 0, color: 'var(--danger)', fontSize: '1rem' }}>
              Terminate Stream Session
            </h3>
            <p style={{ margin: 0, fontSize: '0.82rem', color: 'var(--text-2)' }}>
              Are you sure you want to forcibly disconnect this viewer's stream?
            </p>
            <input aria-label="Reason for termination"
              type="text"
              value={terminationReason}
              onChange={e => setTerminationReason(e.target.value)}
              placeholder="Reason for termination"
              style={{
                background: 'var(--surface-2)',
                border: '1px solid var(--border)',
                color: 'var(--text-1)',
                padding: '8px 10px',
                borderRadius: '6px',
                fontSize: '0.82rem'
              }}
            />
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px', marginTop: '6px' }}>
              <button data-variant="outline"
                onClick={() => setTerminatingSessionId(null)}
                className="va-btn"
              >
                Cancel
              </button>
              <button data-variant="destructive"
                onClick={handleConfirmTerminate}
                className="va-btn"
              >
                Terminate Session
              </button>
            </div>
          </div>
        </Dialog>
      )}
    </div>
  );
};
