import { Dialog } from '../Controls';
import React, { useState } from 'react';
import { AlertCircle, CheckCircle2, ChevronRight, X, Clock, Users } from 'lucide-react';

export interface ErrorGroupItem {
  fingerprint: string;
  errorName: string;
  message: string;
  count: number;
  firstSeen: string;
  lastSeen: string;
  affectedUsers: number;
  status: 'active' | 'resolved';
  sampleRequest?: {
    method: string;
    url: string;
    clientIp: string;
    userAgent: string;
  };
}

interface ErrorGroupsProps {
  errorGroups: ErrorGroupItem[];
  onResolveError: (fingerprint: string) => Promise<void>;
}

export const ErrorGroups: React.FC<ErrorGroupsProps> = ({
  errorGroups,
  onResolveError
}) => {
  const [selectedError, setSelectedError] = useState<ErrorGroupItem | null>(null);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '20px' }}>
      {/* Header */}
      <div>
        <h2 style={{ margin: 0, fontSize: '1.1rem', color: 'var(--text-1)', fontFamily: 'var(--font-display, Outfit)' }}>
          Real-Time Error Tracking & Fingerprints
        </h2>
        <p style={{ margin: '4px 0 0', fontSize: '0.8rem', color: 'var(--text-3)' }}>
          Exceptions and upstream failure signatures grouped automatically by error fingerprint with sample HTTP context.
        </p>
      </div>

      {/* Error Groups List */}
      <div className="va-panel va-flush" style={{overflow: 'hidden'}}>
        <table style={{ width: '100%', borderCollapse: 'collapse', textAlign: 'left', fontSize: '0.82rem' }}>
          <thead>
            <tr style={{ background: 'var(--surface-2)', borderBottom: '1px solid var(--border)', color: 'var(--text-2)' }}>
              <th style={{ padding: '10px 14px' }}>Error Fingerprint & Message</th>
              <th style={{ padding: '10px 14px' }}>Occurrences</th>
              <th style={{ padding: '10px 14px' }}>Users Affected</th>
              <th style={{ padding: '10px 14px' }}>Last Seen</th>
              <th style={{ padding: '10px 14px' }}>Status</th>
              <th style={{ padding: '10px 14px', textAlign: 'right' }}>Actions</th>
            </tr>
          </thead>
          <tbody>
            {errorGroups.length === 0 ? (
              <tr>
                <td colSpan={6} style={{ padding: '32px 14px', textAlign: 'center', color: 'var(--text-3)' }}>
                  <CheckCircle2 size={24} color="var(--success)" style={{ margin: '0 auto 8px', display: 'block' }} />
                  Zero server errors recorded in telemetry.
                </td>
              </tr>
            ) : (
              errorGroups.map(err => {
                const isResolved = err.status === 'resolved';

                return (
                  <tr
                    key={err.fingerprint}
                    style={{
                      borderBottom: '1px solid var(--border)',
                      opacity: isResolved ? 0.6 : 1
                    }}
                  >
                    <td style={{ padding: '12px 14px', maxWidth: '360px' }}>
                      <div style={{ fontWeight: 600, color: isResolved ? 'var(--text-2)' : 'var(--danger)' }}>
                        {err.errorName}
                      </div>
                      <div style={{ fontSize: '0.74rem', color: 'var(--text-3)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {err.message}
                      </div>
                    </td>

                    <td style={{ padding: '12px 14px', fontWeight: 700, color: 'var(--text-1)' }}>
                      {err.count}
                    </td>

                    <td style={{ padding: '12px 14px', color: 'var(--text-2)' }}>
                      {err.affectedUsers} users
                    </td>

                    <td style={{ padding: '12px 14px', color: 'var(--text-3)' }}>
                      {new Date(err.lastSeen).toLocaleString()}
                    </td>

                    <td style={{ padding: '12px 14px' }}>
                      <span style={{
                        color: isResolved ? 'var(--success)' : 'var(--danger)',
                        border: `1px solid ${isResolved ? 'var(--success)' : 'var(--danger)'}`,
                        borderRadius: '4px',
                        padding: '1px 6px',
                        fontSize: '0.7rem',
                        fontWeight: 700,
                        textTransform: 'uppercase'
                      }}>
                        {err.status}
                      </span>
                    </td>

                    <td style={{ padding: '12px 14px', textAlign: 'right' }}>
                      <div style={{ display: 'inline-flex', gap: '8px' }}>
                        <button data-variant="outline"
                          onClick={() => setSelectedError(err)}
                          className="va-btn"
                        >
                          Inspect
                        </button>

                        {!isResolved && (
                          <button
                            onClick={() => onResolveError(err.fingerprint)}
                            style={{
                              background: 'var(--success)',
                              border: 'none',
                              color: 'var(--on-accent)',
                              borderRadius: '4px',
                              padding: '3px 8px',
                              fontSize: '0.72rem',
                              fontWeight: 700,
                              cursor: 'pointer'
                            }}
                          >
                            Resolve
                          </button>
                        )}
                      </div>
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {/* Inspect Error Drawer / Modal */}
      {selectedError && (
        <Dialog label="Error details" onDismiss={() => setSelectedError(null)}>
          <div className="va-panel" style={{width: '580px', maxWidth: '92vw', display: 'flex', flexDirection: 'column', gap: '14px'}}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <div>
                <h3 style={{ margin: 0, color: 'var(--danger)' }}>{selectedError.errorName}</h3>
                <span style={{ fontSize: '0.76rem', color: 'var(--text-3)' }}>
                  Fingerprint: <code>{selectedError.fingerprint}</code>
                </span>
              </div>
              <button aria-label="Close" title="Close"
                onClick={() => setSelectedError(null)}
                style={{ background: 'transparent', border: 'none', color: 'var(--text-3)', cursor: 'pointer' }}
              >
                <X size={18} />
              </button>
            </div>

            <div>
              <span style={{ fontSize: '0.78rem', fontWeight: 600, color: 'var(--text-2)' }}>Error Message:</span>
              <pre style={{
                background: 'var(--surface-2)',
                border: '1px solid var(--border)',
                padding: '10px',
                borderRadius: '6px',
                fontSize: '0.76rem',
                color: 'var(--text-1)',
                whiteSpace: 'pre-wrap'
              }}>
                {selectedError.message}
              </pre>
            </div>

            {selectedError.sampleRequest && (
              <div>
                <span style={{ fontSize: '0.78rem', fontWeight: 600, color: 'var(--text-2)' }}>Sample Request Context:</span>
                <pre style={{
                  background: 'var(--surface-2)',
                  border: '1px solid var(--border)',
                  padding: '10px',
                  borderRadius: '6px',
                  fontSize: '0.74rem',
                  color: 'var(--text-2)'
                }}>
                  {JSON.stringify(selectedError.sampleRequest, null, 2)}
                </pre>
              </div>
            )}

            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px', marginTop: '6px' }}>
              <button data-variant="outline"
                onClick={() => setSelectedError(null)}
                className="va-btn"
              >
                Close
              </button>
              {selectedError.status !== 'resolved' && (
                <button
                  onClick={async () => {
                    await onResolveError(selectedError.fingerprint);
                    setSelectedError(null);
                  }}
                  style={{
                    background: 'var(--success)',
                    border: 'none',
                    color: 'var(--on-accent)',
                    padding: '7px 16px',
                    borderRadius: '6px',
                    fontWeight: 700,
                    cursor: 'pointer'
                  }}
                >
                  Mark Resolved
                </button>
              )}
            </div>
          </div>
        </Dialog>
      )}
    </div>
  );
};
