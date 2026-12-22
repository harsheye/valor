import { Dialog } from './Controls';
import React, { useState } from 'react';
import { 
  X, 
  Copy, 
  Check, 
  Globe, 
  MapPin, 
  Monitor, 
  Smartphone, 
  Tablet, 
  Clock, 
  Calendar, 
  Activity, 
  ExternalLink, 
  ShieldAlert, 
  Server, 
  Wifi, 
  FileText,
  Filter,
  CheckCircle2,
  AlertTriangle
} from 'lucide-react';

interface VisitorDevice {
  deviceId: string;
  mediaAccess?: {title:string;ip:string;profileName:string;userId:string|null;accessedAt:number}[];
  firstSeen: string;
  lastSeen: string;
  visitCount: number;
  totalDurationSeconds: number;
  totalRequests: number;
  bytesTransferred: number;
  lastIp: string;
  ips: string[];
  userAgent?: string;
  browser: string;
  os: string;
  device: string;
  userId?: string;
  profileName?: string;
  embedCallsCount: number;
  embedReferers: string[];
  lastPath?: string;
  country?: string;
  countryCode?: string;
  city?: string;
  region?: string;
  isp?: string;
  org?: string;
  lat?: number | string;
  lon?: number | string;
  reverseDns?: string;
  flag?: string;
}

interface TrafficLog {
  id: string | number;
  timestamp: number | string;
  ip: string;
  method: string;
  path: string;
  statusCode: number;
  latencyMs: number;
  bytes: number;
  browser: string;
  os: string;
  device?: string;
  userId?: string;
  deviceId?: string;
  referer?: string;
  isEmbed?: boolean;
}

interface DeviceDetailModalProps {
  device: VisitorDevice | null;
  logs: TrafficLog[];
  loading: boolean;
  onClose: () => void;
  onFilterDeviceLogs: (deviceId: string) => void;
  onBlockIp: (ip: string) => void;
  onCopy: (text: string, id: string) => void;
  copiedId: string | null;
}

function formatBytes(bytes: number): string {
  const b = Math.max(0, bytes || 0);
  if (b === 0) return '0 B';
  const k = 1024;
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = Math.floor(Math.log(b) / Math.log(k));
  return parseFloat((b / Math.pow(k, i)).toFixed(2)) + ' ' + sizes[i];
}

function formatDuration(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds || 0));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  const remSec = s % 60;
  if (m < 60) return `${m}m ${remSec}s`;
  const h = Math.floor(m / 60);
  const remMin = m % 60;
  return `${h}h ${remMin}m`;
}

function formatDate(dateStr: string): string {
  if (!dateStr) return 'N/A';
  try {
    const d = new Date(dateStr.endsWith('Z') || dateStr.includes('T') ? dateStr : `${dateStr}Z`);
    if (isNaN(d.getTime())) return dateStr;
    return d.toLocaleString('en-US', {
      month: 'short',
      day: 'numeric',
      year: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit'
    });
  } catch (e) {
    return dateStr;
  }
}

export const DeviceDetailModal: React.FC<DeviceDetailModalProps> = ({
  device,
  logs,
  loading,
  onClose,
  onFilterDeviceLogs,
  onBlockIp,
  onCopy,
  copiedId
}) => {
  const [activeSubTab, setActiveSubTab] = useState<'profile' | 'logs' | 'referrers'>('profile');

  if (!device) return null;

  const isRecent = (() => {
    try {
      const d = new Date(device.lastSeen.endsWith('Z') || device.lastSeen.includes('T') ? device.lastSeen : `${device.lastSeen}Z`);
      return (Date.now() - d.getTime()) < 15 * 60 * 1000;
    } catch {
      return false;
    }
  })();

  const DeviceIcon = device.device?.toLowerCase() === 'mobile' 
    ? Smartphone 
    : (device.device?.toLowerCase() === 'tablet' ? Tablet : Monitor);

  return (
    <Dialog label="Device details" onDismiss={onClose} backdropClose>
      <div 
        style={{
          width: '100%',
          maxWidth: '850px',
          maxHeight: '90vh',
          backgroundColor: 'var(--surface-1)',
          border: '1px solid var(--border)',
          borderRadius: '16px',
          boxShadow: 'var(--shadow)',
          display: 'flex',
          flexDirection: 'column',
          overflow: 'hidden'
        }}
        onClick={e => e.stopPropagation()}
      >
        {/* Modal Header */}
        <div style={{
          padding: '1.25rem 1.75rem',
          borderBottom: '1px solid rgba(255, 255, 255, 0.08)',
          backgroundColor: 'var(--surface-2)',
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center'
        }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: '12px' }}>
            <div style={{
              width: '42px',
              height: '42px',
              borderRadius: '10px',
              backgroundColor: 'rgba(56, 189, 248, 0.12)',
              border: '1px solid rgba(56, 189, 248, 0.3)',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              color: 'var(--accent)'
            }}>
              <DeviceIcon size={22} />
            </div>
            <div>
              <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                <h3 style={{ margin: 0, fontSize: '1.05rem', fontWeight: 600, color: 'var(--text-1)' }}>
                  Device Intelligence Dossier
                </h3>
                <span style={{
                  fontSize: '0.68rem',
                  padding: '2px 8px',
                  borderRadius: '12px',
                  fontWeight: 600,
                  backgroundColor: isRecent ? 'rgba(34, 197, 94, 0.15)' : 'rgba(148, 163, 184, 0.15)',
                  color: isRecent ? 'var(--success)' : 'var(--text-3)',
                  border: isRecent ? '1px solid rgba(34, 197, 94, 0.3)' : '1px solid rgba(148, 163, 184, 0.3)'
                }}>
                  {isRecent ? '● Active Now' : 'Offline'}
                </span>
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginTop: '3px' }}>
                <span style={{ fontFamily: 'monospace', fontSize: '0.78rem', color: 'var(--text-3)' }}>
                  {device.deviceId}
                </span>
                <button
                  onClick={() => onCopy(device.deviceId, `modal-id-${device.deviceId}`)}
                  style={{
                    background: 'none',
                    border: 'none',
                    cursor: 'pointer',
                    color: copiedId === `modal-id-${device.deviceId}` ? 'var(--success)' : 'var(--text-3)',
                    padding: 0
                  }}
                  title="Copy Device ID"
                >
                  {copiedId === `modal-id-${device.deviceId}` ? <Check size={13} /> : <Copy size={13} />}
                </button>
              </div>
            </div>
          </div>

          <button aria-label="Close" title="Close"
            onClick={onClose}
            style={{
              background: 'rgba(255, 255, 255, 0.05)',
              border: '1px solid var(--border)',
              borderRadius: '8px',
              padding: '6px',
              cursor: 'pointer',
              color: 'var(--text-3)',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              transition: 'background-color var(--speed)'
            }}
          >
            <X size={18} />
          </button>
        </div>

        {/* Modal Subtabs */}
        <div style={{
          display: 'flex',
          borderBottom: '1px solid rgba(255, 255, 255, 0.08)',
          backgroundColor: 'var(--surface-2)',
          overflowX:'auto',padding: '0 1.5rem'
        }}>
          {[
            { id: 'profile', label: 'Device Profile & GeoIP' },
            { id: 'logs', label: `Recent Request Logs (${logs.length})` },
            { id: 'referrers', label: `Embed Referrers (${device.embedReferers?.length || 0})` }
          ].map(tab => (
            <button
              key={tab.id}
              onClick={() => setActiveSubTab(tab.id as any)}
              style={{
                padding: '10px 16px',
                background: 'none',
                border: 'none',
                borderBottom: activeSubTab === tab.id ? '2px solid var(--accent)' : '2px solid transparent',
                color: activeSubTab === tab.id ? 'var(--accent)' : 'var(--text-3)',
                fontSize: '0.82rem',
                fontWeight: activeSubTab === tab.id ? 600 : 500,
                cursor: 'pointer'
              }}
            >
              {tab.label}
            </button>
          ))}
        </div>

        {/* Modal Body */}
        <div style={{ padding: '1.5rem', overflowY: 'auto', flex: 1 }}>
          {activeSubTab === 'profile' && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: '1.25rem' }}>
              
              <section className="va-panel">
                <h3>Media access</h3>
                <p>Latest 50 player starts or changes on this browser. Opening an embedded player does not confirm playback.</p>
                {device.mediaAccess?.length ? <div><table>
                  <thead><tr><th>Media</th><th>Profile</th><th>IP address</th><th>Time</th></tr></thead>
                  <tbody>{device.mediaAccess.map((item,index)=><tr key={index}>
                    <td>{item.title}</td><td>{item.userId ? item.profileName : 'Guest'}{item.userId && <div><small>{item.userId}</small></div>}</td>
                    <td>{item.ip}</td><td>{new Date(item.accessedAt).toLocaleString()}</td>
                  </tr>)}</tbody>
                </table></div> : <p>No media access recorded for this browser.</p>}
              </section>
              {/* Geolocation & Reverse DNS Card */}
              <div style={{
                backgroundColor: 'var(--surface-2)',
                border: '1px solid var(--border)',
                borderRadius: '12px',
                padding: '1.25rem'
              }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '1rem' }}>
                  <Globe size={18} color="var(--accent)" />
                  <h4 style={{ margin: 0, fontSize: '0.9rem', fontWeight: 600, color: 'var(--text-1)' }}>
                    Network & Geolocation Intelligence
                  </h4>
                </div>

                <div style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 220px), 1fr))',
                  gap: '1rem'
                }}>
                  {/* Real IP */}
                  <div>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>
                      Real Client IP
                    </span>
                    <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginTop: '3px' }}>
                      <span style={{ fontFamily: 'monospace', fontSize: '0.88rem', color: 'var(--text-1)', fontWeight: 600 }}>
                        {device.lastIp || '127.0.0.1'}
                      </span>
                      <button
                        onClick={() => onCopy(device.lastIp, `modal-ip-${device.lastIp}`)}
                        style={{ background: 'none', border: 'none', cursor: 'pointer', color: copiedId === `modal-ip-${device.lastIp}` ? 'var(--success)' : 'var(--text-3)', padding: 0 }}
                      >
                        {copiedId === `modal-ip-${device.lastIp}` ? <Check size={12} /> : <Copy size={12} />}
                      </button>
                    </div>
                  </div>

                  {/* Reverse IP / Hostname */}
                  <div>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>
                      Reverse DNS / Hostname
                    </span>
                    <div style={{ display: 'flex', alignItems: 'center', gap: '6px', marginTop: '3px' }}>
                      <Wifi size={13} color="var(--accent)" />
                      <span style={{ fontSize: '0.84rem', color: 'var(--accent)', wordBreak: 'break-all' }}>
                        {device.reverseDns || device.org || 'No PTR Record'}
                      </span>
                    </div>
                  </div>

                  {/* Location & Flag */}
                  <div>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>
                      Location
                    </span>
                    <div style={{ display: 'flex', alignItems: 'center', gap: '6px', marginTop: '3px' }}>
                      <span style={{ fontSize: '1.1rem' }}>{device.flag || ''}</span>
                      <span style={{ fontSize: '0.86rem', color: 'var(--text-1)' }}>
                        {device.city ? `${device.city}, ` : ''}{device.region ? `${device.region}, ` : ''}{device.country || 'Unknown'}
                      </span>
                    </div>
                  </div>

                  {/* ISP & ASN */}
                  <div>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>
                      ISP / Network Organization
                    </span>
                    <div style={{ fontSize: '0.84rem', color: 'var(--text-2)', marginTop: '3px' }}>
                      {device.isp || device.org || 'Local Network'}
                    </div>
                  </div>
                </div>

                {/* Historical IPs */}
                {device.ips && device.ips.length > 1 && (
                  <div style={{ marginTop: '1rem', paddingTop: '0.75rem', borderTop: '1px solid rgba(255, 255, 255, 0.06)' }}>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>
                      All Recorded IP Addresses for this Device ({device.ips.length})
                    </span>
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: '6px', marginTop: '6px' }}>
                      {device.ips.map((ip, i) => (
                        <span key={i} style={{
                          fontFamily: 'monospace',
                          fontSize: '0.74rem',
                          padding: '2px 8px',
                          borderRadius: '6px',
                          backgroundColor: 'var(--surface-2)',
                          color: 'var(--text-2)'
                        }}>
                          {ip}
                        </span>
                      ))}
                    </div>
                  </div>
                )}
              </div>

              {/* Engagement & Visit Statistics */}
              <div style={{
                backgroundColor: 'var(--surface-2)',
                border: '1px solid var(--border)',
                borderRadius: '12px',
                padding: '1.25rem'
              }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '1rem' }}>
                  <Activity size={18} color="var(--success)" />
                  <h4 style={{ margin: 0, fontSize: '0.9rem', fontWeight: 600, color: 'var(--text-1)' }}>
                    Engagement & Lifetime Telemetry
                  </h4>
                </div>

                <div style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 180px), 1fr))',
                  gap: '1rem'
                }}>
                  {/* Visit Count */}
                  <div style={{
                    padding: '0.75rem 1rem',
                    backgroundColor: 'var(--surface-2)',
                    borderRadius: '8px',
                    border: '1px solid var(--border)'
                  }}>
                    <span style={{ fontSize: '0.7rem', color: 'var(--text-3)', textTransform: 'uppercase' }}>Visit Count</span>
                    <div style={{ fontSize: '1.25rem', fontWeight: 700, color: 'var(--accent)', marginTop: '2px' }}>
                      {device.visitCount} visits
                    </div>
                  </div>

                  {/* Total Duration */}
                  <div style={{
                    padding: '0.75rem 1rem',
                    backgroundColor: 'var(--surface-2)',
                    borderRadius: '8px',
                    border: '1px solid var(--border)'
                  }}>
                    <span style={{ fontSize: '0.7rem', color: 'var(--text-3)', textTransform: 'uppercase' }}>Total Dwell Time</span>
                    <div style={{ fontSize: '1.25rem', fontWeight: 700, color: 'var(--success)', marginTop: '2px' }}>
                      {formatDuration(device.totalDurationSeconds)}
                    </div>
                  </div>

                  {/* Total Requests */}
                  <div style={{
                    padding: '0.75rem 1rem',
                    backgroundColor: 'var(--surface-2)',
                    borderRadius: '8px',
                    border: '1px solid var(--border)'
                  }}>
                    <span style={{ fontSize: '0.7rem', color: 'var(--text-3)', textTransform: 'uppercase' }}>HTTP Requests</span>
                    <div style={{ fontSize: '1.25rem', fontWeight: 700, color: 'var(--warning)', marginTop: '2px' }}>
                      {device.totalRequests.toLocaleString()}
                    </div>
                  </div>

                  {/* Embed Calls */}
                  <div style={{
                    padding: '0.75rem 1rem',
                    backgroundColor: 'var(--surface-2)',
                    borderRadius: '8px',
                    border: '1px solid var(--border)'
                  }}>
                    <span style={{ fontSize: '0.7rem', color: 'var(--text-3)', textTransform: 'uppercase' }}>Embed Video Calls</span>
                    <div style={{ fontSize: '1.25rem', fontWeight: 700, color: 'var(--accent)', marginTop: '2px' }}>
                      {device.embedCallsCount} streams
                    </div>
                  </div>
                </div>

                {/* Timestamps */}
                <div style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 240px), 1fr))',
                  gap: '1rem',
                  marginTop: '1rem',
                  paddingTop: '0.75rem',
                  borderTop: '1px solid rgba(255, 255, 255, 0.06)'
                }}>
                  <div>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>First Visited</span>
                    <div style={{ fontSize: '0.82rem', color: 'var(--text-2)', marginTop: '2px' }}>
                      {formatDate(device.firstSeen)}
                    </div>
                  </div>
                  <div>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>Last Visited</span>
                    <div style={{ fontSize: '0.82rem', color: 'var(--text-2)', marginTop: '2px' }}>
                      {formatDate(device.lastSeen)}
                    </div>
                  </div>
                  <div>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>Data Transferred</span>
                    <div style={{ fontSize: '0.82rem', color: 'var(--text-2)', marginTop: '2px' }}>
                      {formatBytes(device.bytesTransferred)}
                    </div>
                  </div>
                </div>
              </div>

              {/* Client & Browser Environment */}
              <div style={{
                backgroundColor: 'var(--surface-2)',
                border: '1px solid var(--border)',
                borderRadius: '12px',
                padding: '1.25rem'
              }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '1rem' }}>
                  <Server size={18} color="var(--warning)" />
                  <h4 style={{ margin: 0, fontSize: '0.9rem', fontWeight: 600, color: 'var(--text-1)' }}>
                    Hardware & Browser Environment
                  </h4>
                </div>

                <div style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', marginBottom: '0.75rem' }}>
                  <span style={{
                    padding: '4px 10px',
                    borderRadius: '6px',
                    backgroundColor: 'rgba(56, 189, 248, 0.1)',
                    border: '1px solid rgba(56, 189, 248, 0.25)',
                    color: 'var(--accent)',
                    fontSize: '0.78rem',
                    fontWeight: 600
                  }}>
                    {device.browser}
                  </span>
                  <span style={{
                    padding: '4px 10px',
                    borderRadius: '6px',
                    backgroundColor: 'rgba(168, 85, 247, 0.1)',
                    border: '1px solid rgba(168, 85, 247, 0.25)',
                    color: 'var(--accent)',
                    fontSize: '0.78rem',
                    fontWeight: 600
                  }}>
                    {device.os}
                  </span>
                  <span style={{
                    padding: '4px 10px',
                    borderRadius: '6px',
                    backgroundColor: 'rgba(34, 197, 94, 0.1)',
                    border: '1px solid rgba(34, 197, 94, 0.25)',
                    color: 'var(--success)',
                    fontSize: '0.78rem',
                    fontWeight: 600
                  }}>
                    {device.device}
                  </span>
                </div>

                {device.userAgent && (
                  <div>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)', textTransform: 'uppercase', fontWeight: 600 }}>Raw User-Agent</span>
                    <div style={{
                      backgroundColor: 'var(--surface-2)',
                      padding: '8px 12px',
                      borderRadius: '8px',
                      fontFamily: 'monospace',
                      fontSize: '0.72rem',
                      color: 'var(--text-3)',
                      marginTop: '4px',
                      wordBreak: 'break-all'
                    }}>
                      {device.userAgent}
                    </div>
                  </div>
                )}
              </div>

            </div>
          )}

          {activeSubTab === 'logs' && (
            <div>
              {loading ? (
                <div style={{ textAlign: 'center', padding: '2rem', color: 'var(--text-3)' }}>
                  Loading recent device logs...
                </div>
              ) : logs.length === 0 ? (
                <div style={{ textAlign: 'center', padding: '2rem', color: 'var(--text-3)' }}>
                  No recent request logs recorded for this device.
                </div>
              ) : (
                <div style={{ overflowX: 'auto' }}>
                  <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: '0.78rem', textAlign: 'left' }}>
                    <thead>
                      <tr style={{
                        color: 'var(--text-3)',
                        borderBottom: '1px solid rgba(255, 255, 255, 0.08)',
                        textTransform: 'uppercase',
                        fontSize: '0.7rem'
                      }}>
                        <th style={{ padding: '8px 10px' }}>Time</th>
                        <th style={{ padding: '8px 10px' }}>Status</th>
                        <th style={{ padding: '8px 10px' }}>Method</th>
                        <th style={{ padding: '8px 10px' }}>Path</th>
                        <th style={{ padding: '8px 10px' }}>Latency</th>
                        <th style={{ padding: '8px 10px' }}>Size</th>
                      </tr>
                    </thead>
                    <tbody>
                      {logs.map((log, idx) => (
                        <tr key={idx} style={{
                          borderBottom: '1px solid rgba(255, 255, 255, 0.04)'
                        }}>
                          <td style={{ padding: '8px 10px', color: 'var(--text-3)' }}>
                            {formatDate(typeof log.timestamp === 'number' ? new Date(log.timestamp).toISOString() : log.timestamp)}
                          </td>
                          <td style={{ padding: '8px 10px' }}>
                            <span style={{
                              padding: '2px 6px',
                              borderRadius: '4px',
                              fontSize: '0.72rem',
                              fontWeight: 600,
                              backgroundColor: log.statusCode < 300 ? 'rgba(34, 197, 94, 0.15)' : (log.statusCode < 400 ? 'rgba(59, 130, 246, 0.15)' : 'rgba(239, 68, 68, 0.15)'),
                              color: log.statusCode < 300 ? 'var(--success)' : (log.statusCode < 400 ? 'var(--accent)' : 'var(--danger)')
                            }}>
                              {log.statusCode}
                            </span>
                          </td>
                          <td style={{ padding: '8px 10px', fontWeight: 600, color: 'var(--text-1)' }}>
                            {log.method}
                          </td>
                          <td style={{ padding: '8px 10px', fontFamily: 'monospace', color: 'var(--text-2)', maxWidth: '250px', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }} title={log.path}>
                            {log.path}
                          </td>
                          <td style={{ padding: '8px 10px', color: 'var(--text-3)' }}>
                            {log.latencyMs}ms
                          </td>
                          <td style={{ padding: '8px 10px', color: 'var(--text-3)' }}>
                            {formatBytes(log.bytes)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          )}

          {activeSubTab === 'referrers' && (
            <div>
              {(!device.embedReferers || device.embedReferers.length === 0) ? (
                <div style={{ textAlign: 'center', padding: '2rem', color: 'var(--text-3)' }}>
                  No external embed referrers recorded for this device. (Direct platform viewer)
                </div>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
                  {device.embedReferers.map((ref, idx) => (
                    <div key={idx} style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      padding: '10px 14px',
                      backgroundColor: 'var(--surface-2)',
                      borderRadius: '8px',
                      border: '1px solid var(--border)'
                    }}>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '8px', overflow: 'hidden' }}>
                        <ExternalLink size={14} color="var(--accent)" />
                        <span style={{ fontSize: '0.8rem', color: 'var(--text-1)', wordBreak: 'break-all' }}>
                          {ref}
                        </span>
                      </div>
                      <a 
                        href={ref} 
                        target="_blank" 
                        rel="noreferrer"
                        style={{
                          fontSize: '0.74rem',
                          color: 'var(--accent)',
                          textDecoration: 'none',
                          padding: '4px 8px',
                          borderRadius: '6px',
                          backgroundColor: 'rgba(56, 189, 248, 0.1)',
                          flexShrink: 0
                        }}
                      >
                        Open Site
                      </a>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Modal Footer Actions */}
        <div style={{
          padding: '1rem 1.75rem',
          borderTop: '1px solid rgba(255, 255, 255, 0.08)',
          backgroundColor: 'var(--surface-2)',
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          flexWrap: 'wrap',
          gap: '8px'
        }}>
          <button
            onClick={() => onBlockIp(device.lastIp)}
            style={{
              padding: '7px 14px',
              borderRadius: '8px',
              border: '1px solid rgba(239, 68, 68, 0.3)',
              backgroundColor: 'rgba(239, 68, 68, 0.1)',
              color: 'var(--danger)',
              fontSize: '0.8rem',
              fontWeight: 600,
              cursor: 'pointer',
              display: 'flex',
              alignItems: 'center',
              gap: '6px'
            }}
          >
            <ShieldAlert size={15} />
            Block Client IP
          </button>

          <div style={{ display: 'flex', gap: '10px' }}>
            <button
              onClick={() => {
                onFilterDeviceLogs(device.deviceId);
                onClose();
              }}
              style={{
                padding: '7px 14px',
                borderRadius: '8px',
                border: '1px solid rgba(56, 189, 248, 0.3)',
                backgroundColor: 'rgba(56, 189, 248, 0.12)',
                color: 'var(--accent)',
                fontSize: '0.8rem',
                fontWeight: 600,
                cursor: 'pointer',
                display: 'flex',
                alignItems: 'center',
                gap: '6px'
              }}
            >
              <Filter size={15} />
              Filter in Traffic Feed
            </button>
            <button data-variant="outline"
              onClick={onClose}
              className="va-btn"
            >
              Close
            </button>
          </div>
        </div>

      </div>
    </Dialog>
  );
};
