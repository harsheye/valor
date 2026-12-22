import React from 'react';
import { AlertCircle, AlertTriangle, Info, X, Check, Clock } from 'lucide-react';

export interface ToastItem {
  id: string;
  severity: 'info' | 'warning' | 'critical';
  title: string;
  message: string;
  timestamp: string;
}

interface EventToastProps {
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
  onAcknowledge?: (id: string) => void;
}

export const EventToastContainer: React.FC<EventToastProps> = ({
  toasts,
  onDismiss,
  onAcknowledge
}) => {
  if (toasts.length === 0) return null;

  return (
    <div
      aria-live="polite"
      aria-atomic="true"
      style={{
        position: 'fixed',
        bottom: '24px',
        right: '24px',
        zIndex: 95,
        display: 'flex',
        flexDirection: 'column',
        gap: '8px',
        maxWidth: 'min(380px, calc(100vw - 48px))',
        pointerEvents: 'none'
      }}
    >
      {toasts.map(t => {
        const isCritical = t.severity === 'critical';
        const isWarning = t.severity === 'warning';
        const borderColor = isCritical ? 'var(--danger)' : (isWarning ? 'var(--warning)' : 'var(--accent)');
        const iconColor = borderColor;

        return (
          <div
            key={t.id}
            style={{
              pointerEvents: 'auto',
              background: 'var(--surface-2)',
              borderLeft: `4px solid ${borderColor}`,
              borderTop: '1px solid var(--border)',
              borderRight: '1px solid var(--border)',
              borderBottom: '1px solid var(--border)',
              borderRadius: 'var(--radius-sm)',
              padding: '12px 14px',
              boxShadow: 'var(--shadow)',
              display: 'flex',
              flexDirection: 'column',
              gap: '6px',
              animation: 'fadeInRise 0.3s ease'
            }}
          >
            <div style={{ display: 'flex', alignItems: 'flex-start', justifyContent: 'space-between', gap: '8px' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                {isCritical ? <AlertCircle size={16} color={iconColor} /> : (isWarning ? <AlertTriangle size={16} color={iconColor} /> : <Info size={16} color={iconColor} />)}
                <span style={{ fontWeight: 600, fontSize: '0.84rem', color: 'var(--text-1)' }}>
                  {t.title}
                </span>
              </div>
              <button aria-label="Close" title="Close"
                onClick={() => onDismiss(t.id)}
                style={{ background: 'transparent', border: 'none', color: 'var(--text-3)', cursor: 'pointer' }}
              >
                <X size={14} />
              </button>
            </div>

            <p style={{ margin: 0, fontSize: '0.78rem', color: 'var(--text-2)', lineHeight: 1.4 }}>
              {t.message}
            </p>

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginTop: '4px' }}>
              <span style={{ fontSize: '0.7rem', color: 'var(--text-3)' }}>
                {new Date(t.timestamp).toLocaleTimeString()}
              </span>
              {onAcknowledge && (
                <button
                  onClick={() => onAcknowledge(t.id)}
                  style={{
                    background: 'var(--accent-soft)',
                    border: '1px solid var(--accent)',
                    color: 'var(--accent)',
                    padding: '2px 8px',
                    borderRadius: '4px',
                    fontSize: '0.72rem',
                    fontWeight: 600,
                    cursor: 'pointer'
                  }}
                >
                  Acknowledge
                </button>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
};
