import React from 'react';
import { ArrowLeft, Lock, Unlock, Terminal, X, Sun } from 'lucide-react';
import type { ToneMappingMode } from './ToneMappingFilters';

export interface PlayerTopBarProps {
  title: string;
  episodeInfo?: string;
  onBack: () => void;
  currentMode?: 'simple' | 'server';
  onSwitchMode?: (mode: 'simple' | 'server') => void;
  isLocked?: boolean;
  onToggleLock?: () => void;
  showConsole?: boolean;
  onToggleConsole?: () => void;
  onClose?: () => void;
  toneMappingMode?: ToneMappingMode;
  onCycleToneMapping?: () => void;
  isX265OrHdr?: boolean;
  isEmbed?: boolean;
  showCloseButton?: boolean;
}

export const PlayerTopBar: React.FC<PlayerTopBarProps> = ({
  title,
  episodeInfo,
  onBack,
  currentMode = 'simple',
  onSwitchMode,
  isLocked = false,
  onToggleLock,
  showConsole,
  onToggleConsole,
  onClose,
  toneMappingMode = 'off',
  onCycleToneMapping,
  isX265OrHdr = false
}) => {
  return (
    <div
      className="player-top-bar"
      style={{
        position: 'absolute',
        top: 0,
        left: 0,
        right: 0,
        padding: '20px 28px',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        background: 'var(--player-overlay-gradient-top, linear-gradient(to bottom, var(--scrim) 0%, transparent 100%))',
        zIndex: 100,
        pointerEvents: 'auto',
        userSelect: 'none'
      }}
      onClick={(e) => e.stopPropagation()}
    >
      {/* Left: Back & Title */}
      <div style={{ display: 'flex', alignItems: 'center', gap: '16px', minWidth: 0, flex: 1 }}>
        <button
          onClick={onBack}
          style={{
            background: 'rgba(255, 255, 255, 0.08)',
            border: '1px solid var(--border-color, rgba(255, 255, 255, 0.12))',
            borderRadius: '50%',
            width: '40px',
            height: '40px',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            color: '#ffffff',
            cursor: 'pointer',
            transition: 'all 0.2s ease',
            flexShrink: 0
          }}
          onMouseEnter={e => {
            e.currentTarget.style.background = 'var(--card-hover-bg, rgba(255, 255, 255, 0.18))';
            e.currentTarget.style.borderColor = 'var(--accent)';
          }}
          onMouseLeave={e => {
            e.currentTarget.style.background = 'rgba(255, 255, 255, 0.08)';
            e.currentTarget.style.borderColor = 'var(--border-color, rgba(255, 255, 255, 0.12))';
          }}
          title="Back (Esc)"
        >
          <ArrowLeft size={20} />
        </button>

        <div style={{ display: 'flex', flexDirection: 'column', minWidth: 0 }}>
          <h1 style={{
            fontSize: '18px',
            fontWeight: 700,
            margin: 0,
            color: 'var(--text-primary, #ffffff)',
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            fontFamily: 'var(--font-sans)'
          }}>
            {title}
          </h1>
          {episodeInfo && (
            <span style={{
              fontSize: '13px',
              color: 'var(--text-muted, #9ca3af)',
              marginTop: '2px',
              fontWeight: 500
            }}>
              {episodeInfo}
            </span>
          )}
        </div>
      </div>

      {/* Right: Actions */}
      <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
        {/* Lock UI Button */}
        {onToggleLock && (
          <button
            onClick={onToggleLock}
            style={{
              background: 'transparent',
              border: 'none',
              color: isLocked ? 'var(--accent)' : 'rgba(255, 255, 255, 0.7)',
              cursor: 'pointer',
              padding: '8px',
              borderRadius: '8px'
            }}
            title={isLocked ? 'Unlock UI' : 'Lock UI'}
          >
            {isLocked ? <Lock size={18} /> : <Unlock size={18} />}
          </button>
        )}

        {/* HDR / x265 Tone Mapping Pill */}
        {onCycleToneMapping && (
          <button
            onClick={onCycleToneMapping}
            title={`HDR Tone Mapping: ${toneMappingMode.toUpperCase()} (Click to cycle modes: ACES -> Vibrant -> Reinhard -> Off)`}
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              gap: '6px',
              padding: '4px 12px',
              borderRadius: '20px',
              fontSize: '0.75rem',
              fontWeight: 600,
              cursor: 'pointer',
              border: toneMappingMode !== 'off' 
                ? '1px solid rgba(245, 158, 11, 0.6)' 
                : '1px solid rgba(148, 163, 184, 0.3)',
              backgroundColor: toneMappingMode !== 'off' 
                ? 'rgba(245, 158, 11, 0.18)' 
                : 'rgba(30, 41, 59, 0.7)',
              color: toneMappingMode !== 'off' ? '#fbbf24' : '#94a3b8',
              backdropFilter: 'blur(8px)',
              transition: 'all 0.2s',
              letterSpacing: '0.02em',
              marginRight: '4px'
            }}
          >
            <Sun size={13} color={toneMappingMode !== 'off' ? '#fbbf24' : '#94a3b8'} />
            <span>Tone Map: {toneMappingMode === 'off' ? (isX265OrHdr ? 'Off (HDR)' : 'Off') : toneMappingMode.toUpperCase()}</span>
          </button>
        )}

        {/* Console Overlay Toggle */}
        {onToggleConsole && (
          <button
            onClick={onToggleConsole}
            style={{
              background: 'transparent',
              border: 'none',
              color: showConsole ? 'var(--accent)' : 'rgba(255, 255, 255, 0.7)',
              cursor: 'pointer',
              padding: '8px',
              borderRadius: '8px'
            }}
            title="Stream Stats Console"
          >
            <Terminal size={18} />
          </button>
        )}

        {/* Close Button */}
        {onClose && (
          <button
            onClick={onClose}
            style={{
              background: 'transparent',
              border: 'none',
              color: 'rgba(255, 255, 255, 0.7)',
              cursor: 'pointer',
              padding: '8px',
              borderRadius: '8px'
            }}
            title="Close"
          >
            <X size={20} />
          </button>
        )}
      </div>
    </div>
  );
};
