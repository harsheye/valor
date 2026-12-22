import { playerForTheme, defaultTheme } from './utils/playerTheme';
import { classify, useCollections } from './components/collections/useCollections';
import type { ActionModes } from './components/player/actionModes';
import { useState, useEffect, useRef, Component, useCallback, useMemo, type ReactNode } from 'react';
import { getVideoSourceType, type VideoItem, type CustomAudioTrack, type CustomSubtitleTrack } from './types/media';

class ErrorBoundary extends Component<{ children: ReactNode }, { hasError: boolean; error: any }> {
  constructor(props: { children: ReactNode }) {
    super(props);
    this.state = { hasError: false, error: null };
  }

  static getDerivedStateFromError(error: any) {
    return { hasError: true, error };
  }

  componentDidCatch(error: any, errorInfo: any) {
    console.error("ErrorBoundary caught error details:", error, errorInfo);
  }

  render() {
    if (this.state.hasError) {
      return (
        <div style={{ padding: '2rem', textAlign: 'center', background: 'var(--bg-color)', color: 'var(--text-primary)', minHeight: '100vh', display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center' }}>
          <h2 style={{ fontSize: '1.5rem', fontWeight: 700, color: 'var(--danger)' }}>Something went wrong</h2>
          <p style={{ color: 'var(--text-secondary)', maxWidth: '500px', margin: '1rem 0 1.5rem 0' }}>
            {this.state.error?.message || 'An unexpected error occurred in the application.'}
          </p>
          <div style={{ display: 'flex', gap: '12px' }}>
            <button 
              onClick={() => { this.setState({ hasError: false, error: null }); window.location.reload(); }}
              style={{ background: 'var(--accent-color)', color: '#fff', border: 'none', padding: '0.65rem 1.5rem', borderRadius: '8px', cursor: 'pointer', fontWeight: 600 }}
            >
              Reload Application
            </button>
            <button 
              onClick={() => {
                const emailSubject = 'Valor Player Crash Report';
                const emailBody = `Hi Developer,\n\nValor crashed with the following error:\n\n${this.state.error?.stack || this.state.error?.message || this.state.error}\n\n---\nSystem Information:\nUser Agent: ${navigator.userAgent}\nPlatform: ${navigator.platform}\nTime: ${new Date().toString()}`;
                window.location.href = `mailto:leetwhitesnake0@proton.me?subject=${encodeURIComponent(emailSubject)}&body=${encodeURIComponent(emailBody)}`;
              }}
              style={{ background: 'rgba(239, 68, 68, 0.1)', color: '#ef4444', border: '1px solid rgba(239, 68, 68, 0.2)', padding: '0.65rem 1.5rem', borderRadius: '8px', cursor: 'pointer', fontWeight: 600 }}
            >
              Report Error to Dev
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

import './App.css';
import { ffmpegService } from './services/ffmpeg';
import { LocalVideoPlayer, disposeActiveLocalPlayer } from './components/LocalVideoPlayer';
import { RemoteVideoPlayer } from './components/RemoteVideoPlayer';
import { StreamLoadingOverlay } from './components/StreamLoadingOverlay';
import { Following } from './components/streaming/Following';
import { OnlineEmbedPlayer } from './components/OnlineEmbedPlayer';
import { OnlineDetailsPage } from './components/OnlineDetailsPage';
import { EmbedPlayerPage } from './pages/EmbedPlayerPage';
import { GraphQLStorageProvider } from './services/storage/GraphQLStorageProvider';
import { LocalIndexedDBProvider } from './services/storage/LocalIndexedDBProvider';
import { collectLocalVideos, syncProfileDataToCloud } from './services/storage/cloudSync';
import { ActorDetailsPage } from './components/ActorDetailsPage';
import { OnlineVideoPlayer } from './components/OnlineVideoPlayer';
import { CustomSelect } from './components/CustomSelect';
import { CalendarView } from './components/CalendarView';
import { LibraryView } from './components/LibraryView';
import { ApiSettingsView } from './components/ApiSettingsView';
import { AuthModal } from './components/auth/AuthModal';
import { CreateAccountModal } from './components/auth/CreateAccountModal';

import { EsportsLiveOverlay } from './components/EsportsLiveOverlay';
import Calendar02 from './components/creative-tim/blocks/calendar-02';
import { classifyVideoTitle } from './utils/libraryClassifier';
import { resolveRemoteMediaName, getCachedMediaFileName } from './utils/corsCheck';
import { saveEmbedSubtitles, getEmbedSubtitlesSync } from './utils/embedSubtitleStorage';
import { 
  Film, UploadCloud, Play, Settings, X, Calendar, List,
  History, Home, Layers, Type, Clock, Sliders, Volume2,
  Maximize, Zap, Coffee, SkipForward, Ban, FastForward, Lock, ChevronRight, ChevronLeft,
  LogOut, Trash2, Plus, Download, UserPlus, Trophy, Radio, RotateCcw,
  HardDrive, Cloud, ShieldCheck, Check, Server, LogIn
} from 'lucide-react';
import { storeFileHandle, getFileHandle, removeFileHandle, verifyPermission, cleanupFileHandles, savePlaylistToStore } from './utils/indexedDB';
import { usePlaylist, makeFingerprint, naturalSortItems, resolveFile, stateToStored, type PlaylistItem } from './hooks/usePlaylist';
import { PlaylistPanel } from './components/PlaylistPanel';
import { getMediaTimestamp, saveMediaTimestamp } from './utils/mediaTimestampStorage';
import { ReloadGuardModal } from './components/ReloadGuardModal';
import { useReloadGuard } from './hooks/useReloadGuard';
import { HttpByteSource, CachedByteSource, detectUrlCapabilities, getBackendProxyUrl, getProxyHeaders } from './services/remote/remoteByteSource';
import { probeContainer, parseMp4, parseMkv, normalizeMkvCodec } from './utils/containerParser';
import { FileByteSource } from './services/local/localByteSource';
import { parseHlsManifest } from './utils/hlsParser';

import { ToggleSwitch } from './components/ToggleSwitch';
import { Sidebar } from './components/Sidebar';
import { MobileTopBar } from './components/MobileTopBar';
import { MobileBottomNav } from './components/MobileBottomNav';
import { isMobileDevice, lockToLandscape, unlockOrientation } from './utils/screenOrientation';
import { HomePage } from './pages/HomePage';
import { HistoryPage } from './pages/HistoryPage';
import { LibraryPage } from './pages/LibraryPage';
import { OnlineStreamPage } from './pages/OnlineStreamPage';
import { SettingsPage } from './pages/SettingsPage';
import {lazy,Suspense} from 'react';
import {PlatformNotices} from './components/PlatformNotices';
const AdminDashboard=lazy(()=>import('./pages/AdminDashboard').then(m=>({default:m.AdminDashboard})));
import { UnderConstructionPage } from './pages/UnderConstructionPage';
import { NotFoundPage } from './pages/NotFoundPage';
import { featureFlagService } from './services/featureFlags';
import { DEFAULT_CACHE_SETTINGS, type CacheSettings } from './services/cache/cachePolicy';
import { 
  initiateTraktPkceAuth, 
  exchangeTraktCodeForToken, 
  fetchTraktUserProfile, 
  getTraktAuthAction, 
  clearTraktAuthState, 
  TRAKT_CLIENT_ID,
  TRAKT_DEFAULT_REDIRECT_URI,
  syncTraktHistory,
  syncTraktRating
} from './services/traktAuth';
import { 
  audioOptions, subOptions, calendarStyleOptions, limitOptions, 
  intervalOptions, toastOptions, uiHideTimeoutOptions, fontOptions, 
  storageModeOptions, ratingThresholdOptions 
} from './utils/constants';



const NotchedFrame: React.FC<{ children: React.ReactNode; resetAction: React.ReactNode }> = ({ children, resetAction }) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const [dimensions, setDimensions] = useState({ width: 0, height: 0 });

  useEffect(() => {
    if (!containerRef.current) return;
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        setDimensions({
          width: entry.contentRect.width,
          height: entry.contentRect.height,
        });
      }
    });
    observer.observe(containerRef.current);
    return () => observer.disconnect();
  }, []);

  const { width: w, height: h } = dimensions;
  const r = 14;   // Outer corner radius
  const nw = 175; // Notch width from right
  const nh = 48;  // Notch height from bottom
  const cr = 8;   // Notch corner curve radius

  const pathD = (w > 0 && h > 0) ? `
    M ${r},0 
    L ${w - r},0 
    A ${r},${r} 0 0 1 ${w},${r} 
    L ${w},${h - nh - cr} 
    A ${cr},${cr} 0 0 1 ${w - cr},${h - nh} 
    L ${w - nw + cr},${h - nh} 
    A ${cr},${cr} 0 0 0 ${w - nw},${h - nh + cr} 
    L ${w - nw},${h - cr} 
    A ${cr},${cr} 0 0 1 ${w - nw - cr},${h} 
    L ${r},${h} 
    A ${r},${r} 0 0 1 0,${h - r} 
    L 0,${r} 
    A ${r},${r} 0 0 1 ${r},0 
    Z
  `.replace(/\s+/g, ' ').trim() : '';

  return (
    <div ref={containerRef} className="notched-container-wrapper" style={{ position: 'relative', width: '100%', height: '100%', overflow: 'visible' }}>
      {/* SVG Continuous Notched Border & Fill */}
      {w > 0 && h > 0 && (
        <svg
          style={{
            position: 'absolute',
            inset: 0,
            width: '100%',
            height: '100%',
            pointerEvents: 'none',
            zIndex: 1,
            overflow: 'visible'
          }}
        >
          <path
            d={pathD}
            fill="var(--card-bg)"
            stroke="var(--border-color)"
            strokeWidth="1.5"
          />
        </svg>
      )}

      {/* Main Inner Content (clipped to notched path) */}
      <div 
        className="notched-content-inner"
        style={{
          position: 'relative',
          zIndex: 2,
          width: '100%',
          height: '100%',
          minHeight: 0,
          overflow: 'hidden',
          display: 'flex',
          flexDirection: 'column',
          boxSizing: 'border-box',
          padding: '0.85rem 1rem',
          clipPath: pathD ? `path('${pathD}')` : undefined
        }}
      >
        {children}
      </div>

      {/* Detached Floating Reset Button docked inside the notched recess */}
      <div
        className="notched-reset-dock"
        style={{
          position: 'absolute',
          bottom: '7px',
          right: '8px',
          zIndex: 50,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center'
        }}
      >
        {resetAction}
      </div>
    </div>
  );
};

export const BACKEND_ORIGIN = 'http://127.0.0.1:50001';

export const sanitizeVideoItem = (v: VideoItem, useIdStream: boolean): VideoItem => {
  if (v && v.type === 'local' && v.localFilePath) {
    const streamUrl = (useIdStream && !v.id.startsWith('url-'))
      ? `${BACKEND_ORIGIN}/local-video-stream?id=${encodeURIComponent(v.id)}&path=${encodeURIComponent(v.localFilePath)}`
      : `${BACKEND_ORIGIN}/local-video-stream?path=${encodeURIComponent(v.localFilePath)}`;
    if (v.url !== streamUrl) {
      return { ...v, url: streamUrl };
    }
  }
  return v;
};

export const sanitizeVideoList = (list: VideoItem[], useIdStream: boolean): VideoItem[] => {
  if (!Array.isArray(list)) return list;
  return list.map(item => sanitizeVideoItem(item, useIdStream));
};

const originalConsoleLog = console.log;
const originalConsoleWarn = console.warn;
const originalConsoleError = console.error;
const originalConsoleInfo = console.info;

const minimizeMessage = (msg: string): string => {
  if (typeof msg !== 'string') return msg;
  if (msg.includes('[FFmpeg Command] ffmpeg')) {
    const match = msg.match(/-ss\s+([^\s]+)\s+-i\s+([^\s]+)\s+-t\s+([^\s]+)\s+-map\s+([^\s]+).*\s+([^\s]+)$/);
    if (match) {
      const [_, ss, input, t, map, output] = match;
      const getBasename = (p: string) => p.split(/[/\\]/).pop() || p;
      return `[FFmpeg Command] ffmpeg -ss ${ss} -i ${getBasename(input)} -t ${t} -map ${map} -> ${getBasename(output)} (minimized)`;
    }
  }
  return msg;
};

// Rate-limited log sender: at most 1 log every 2 minutes
let lastLogApiSentTimestamp = 0;
const LOG_API_RATE_LIMIT_MS = 2 * 60 * 1000; // 2 minutes

const sendLogToServer = (type: string, args: any[]) => {
  try {
    const now = Date.now();
    if (now - lastLogApiSentTimestamp < LOG_API_RATE_LIMIT_MS) {
      return;
    }
    lastLogApiSentTimestamp = now;

    const rawMessage = args.map(a => {
      if (a instanceof Error) return a.stack || a.message;
      if (typeof a === 'object') {
        try { return JSON.stringify(a); } catch { return String(a); }
      }
      return String(a);
    }).join(' ');
    const message = minimizeMessage(rawMessage);
    fetch(`${BACKEND_ORIGIN}/api/log`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ type, message })
    }).catch(() => {});
  } catch {}
};

console.log = (...args) => {
  originalConsoleLog(...args);
};
console.info = (...args) => {
  originalConsoleInfo(...args);
};
console.warn = (...args) => {
  originalConsoleWarn(...args);
  sendLogToServer('WARN', args);
};
console.error = (...args) => {
  originalConsoleError(...args);
  sendLogToServer('ERROR', args);
};

const defaultSettings = {
  keybinds: {
    playPause: ' ',
    rewind: 'ArrowLeft',
    forward: 'ArrowRight',
    fullscreen: 'f',
    exit: 'Escape',
    nextSubtitle: 'b',
    nextAudio: 'v',
    lockControls: 'w',
    openSettings: 'Delete',
    addBookmark: 't',
    toggleMute: 'm',
    audioBoost: 'n',
    frameStep: 'e',
    screenshot: 's'
  },
  defaultAudio: 'ENG',
  defaultSub: 'ENG',
  historyLimit: 10 as number | 'Infinite',
  historySaveInterval: 5 as number,
  theme: defaultTheme as 'midnight-slate' | 'ember-night' | 'forest-mist' | 'valor-crimson' | 'soft-paper' | 'black-ops' | 'auto' | string,
  hideUIOverlays: false,
  hideVideoName: false,
  uiHideTimeout: 1.5,
  toastDuration: 4.0,
  disableAnimations: false,
  pauseOnFocusChange: false,
  focusOnClick: true,
  focusOnClickNoPause: true,
  showPlayButton: true,
  showTimeDisplay: true,
  playerType: 'netflix',
  showPlayBar: true,
  showVolumeControl: true,
  showFullscreen: true,
  allowUiSkipping: true,
  blockSeekingCompletely: false,
  autoSkipIntroOutro: true,
  autoSkipSexScenes: true,
  lockModeActive: false,
  actionModes: {} as ActionModes,
  settingsOrder: [
    'hideUIOverlays', 'hideVideoName', 'showPlayButton', 'showTimeDisplay', 'showPlayBar', 'showVolumeControl',
    'showFullscreen', 'disableAnimations', 'pauseOnFocusChange', 'allowUiSkipping', 'blockSeekingCompletely', 'autoSkipIntroOutro', 'lockModeActive'
  ] as string[],
  saveHistory: true,
  saveTrackPreferences: true,
  saveVolume: true,
  saveSettings: true,
  userId: 'local',
  profileName: 'Local Profile',
  storageMode: 'localstorage' as 'localstorage' | 'file',
  ratingThreshold: 3 as number,
  theIntroDbApiKey: '' as string,
  theIntroDbMode: 'fetch' as 'fetch' | 'send_fetch',
  getOverlayDataFromTmdb: true as boolean,
  tmdbApiKey: '' as string,
  experienceMode: 'local' as 'local' | 'cloud' | 'hybrid',
  overlayPosition: 'middle-left' as 'middle-left' | 'bottom-left' | 'bottom-right' | 'top-left' | 'top-right',
  overlayShowBackground: true as boolean,
  overlayShowRating: true as boolean,
  overlayShowOverview: true as boolean,
  overlayActiveTime: 10 as number,
  openSubtitlesApiKey: '' as string,
  traktAccessToken: '' as string,
  traktRefreshToken: '' as string,
  traktUsername: '' as string,
  traktAvatar: '' as string,
  traktRedirectUri: '' as string,
  traktSyncHistory: true as boolean,
  traktSyncFavorites: true as boolean,
  calendarStyle: 'grid' as 'grid' | 'list',
  isOnboarded: true as boolean,
  subSettings: {
    fontSize: 'medium' as 'small' | 'medium' | 'large' | 'extra-large',
    color: 'white' as 'white' | 'yellow' | 'cyan' | 'green',
    backdrop: 'shadow' as 'none' | 'shadow' | 'opaque',
    fontFamily: 'sans-serif' as 'sans-serif' | 'serif' | 'monospace' | 'poppins' | 'montserrat' | 'outfit' | 'cinzel',
    fontStyle: 'normal' as 'normal' | 'italic' | 'bold',
    customTextColor: '',
    customBgColor: '',
    customSize: 100
  },
  customLoaderUrl: '' as string,
  customLoaderType: 'default' as 'default' | 'image' | 'video' | 'gif',
  spinnerPreset: 'fire-circle' as string,
  accentColor: '' as string,
  radialMenuConfig: {
    console: true,
    audioSubs: true,
    fullscreen: true,
    unlock: true,
    bookmark: true,
    mute: true,
    speed: true,
    pip: false,
    loop: false
  },
  cacheSettings: DEFAULT_CACHE_SETTINGS
};

function App() {
  const [settings, setSettings] = useState<typeof defaultSettings>(() => {
    try {

      const activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
      const settingsKey = activeUserId === 'local' ? 'valor_settings' : `valor_settings_${activeUserId}`;
      const saved = localStorage.getItem(settingsKey);
      
      const isLocal = activeUserId === 'local' || activeUserId.startsWith('local_');
      const activeTheme = localStorage.getItem(`valor_active_theme_${activeUserId}`);
      const baseSettings = {
        ...defaultSettings,
        theme: activeTheme || defaultSettings.theme,
        userId: activeUserId,
        storageMode: isLocal ? ('localstorage' as const) : ('file' as const)
      };

      if (saved) {
        const parsed = JSON.parse(saved);
        if (parsed && typeof parsed === 'object') {
          if (parsed.traktRedirectUri) {
            parsed.traktRedirectUri = parsed.traktRedirectUri.trim().replace(/\/+$/, '');
          }
          return {
            ...baseSettings,
            ...parsed,
            theme: activeTheme || parsed.theme || defaultSettings.theme,
            userId: activeUserId,
            storageMode: isLocal ? ('localstorage' as const) : ('file' as const),
            keybinds: {
              ...defaultSettings.keybinds,
              ...(parsed.keybinds && typeof parsed.keybinds === 'object' ? parsed.keybinds : {})
            },
            subSettings: {
              ...defaultSettings.subSettings,
              ...(parsed.subSettings && typeof parsed.subSettings === 'object' ? parsed.subSettings : {})
            },
            cacheSettings: {
              ...defaultSettings.cacheSettings,
              ...(parsed.cacheSettings && typeof parsed.cacheSettings === 'object' ? parsed.cacheSettings : {})
            }
          };
        }
      }
      return baseSettings;
    } catch (err) {
      return defaultSettings;
    }
  });

  const settingsRef = useRef(settings);
  useEffect(() => {
    settingsRef.current = settings;
  }, [settings]);

  const getUseIdStreamFromStorage = (): boolean => {
    try {
      const activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
      if (activeUserId === 'local' || activeUserId.startsWith('local_')) {
        return false;
      }
      const settingsKey = `valor_settings_${activeUserId}`;
      const saved = localStorage.getItem(settingsKey);
      if (saved) {
        const settingsObj = JSON.parse(saved);
        return settingsObj.storageMode === 'file';
      }
      return false;
    } catch {
      return false;
    }
  };

  const [videosState, rawSetVideos] = useState<VideoItem[]>(() => {
    try {
      const activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
      const videosKey = activeUserId === 'local' ? 'valor_videos' : `valor_videos_${activeUserId}`;
      const saved = localStorage.getItem(videosKey);
      if (saved) {
        const parsed = JSON.parse(saved);
        if (Array.isArray(parsed) && parsed.length > 0) {
          const useIdStreamInit = getUseIdStreamFromStorage();
          return sanitizeVideoList(parsed.map((v: any) => ({
            ...v,
            audioTracks: [],
            subtitleTracks: []
          })), useIdStreamInit);
        }
      }

      // Fallback: If current profile key had no videos, scan localStorage for any existing valor_videos*
      const keys = Object.keys(localStorage);
      for (const k of keys) {
        if (k === 'valor_videos' || k.startsWith('valor_videos_')) {
          const fallbackSaved = localStorage.getItem(k);
          if (fallbackSaved) {
            try {
              const parsed = JSON.parse(fallbackSaved);
              if (Array.isArray(parsed) && parsed.length > 0) {
                // Recover and mirror to active user key
                localStorage.setItem(videosKey, fallbackSaved);
                const useIdStreamInit = getUseIdStreamFromStorage();
                return sanitizeVideoList(parsed.map((v: any) => ({
                  ...v,
                  audioTracks: [],
                  subtitleTracks: []
                })), useIdStreamInit);
              }
            } catch {}
          }
        }
      }
      return [];
    } catch (err) {
      console.error('Failed to parse saved videos:', err);
      return [];
    }
  });

  // Cross-tab sync for settings, active profile, and history
  useEffect(() => {
    const handleStorage = (e: StorageEvent) => {
      if (e.key === 'valor_active_user_id') {
        if (e.newValue) {
          localStorage.setItem('valor_active_user_id', e.newValue);
          const newKey = e.newValue === 'local' ? 'valor_settings' : `valor_settings_${e.newValue}`;
          const newSaved = localStorage.getItem(newKey);
          if (newSaved) {
            try { setSettings({ ...defaultSettings, ...JSON.parse(newSaved), userId: e.newValue }); } catch {}
          } else {
            setSettings({ ...defaultSettings, userId: e.newValue });
          }
          
          const newVideosKey = e.newValue === 'local' ? 'valor_videos' : `valor_videos_${e.newValue}`;
          const newSavedVideos = localStorage.getItem(newVideosKey);
          if (newSavedVideos) {
            try { 
              const parsed = JSON.parse(newSavedVideos);
              if (Array.isArray(parsed)) {
                rawSetVideos(sanitizeVideoList(parsed.map((v: any) => ({...v, audioTracks: [], subtitleTracks: []})), getUseIdStreamFromStorage()));
              }
            } catch {}
          } else {
            rawSetVideos([]);
          }
        }
      } else if (e.key === (settings.userId === 'local' ? 'valor_settings' : `valor_settings_${settings.userId}`)) {
        if (e.newValue) {
          try {
            const newSettings = JSON.parse(e.newValue);
            setSettings(prev => ({ ...prev, ...newSettings }));
          } catch {}
        }
      } else if (e.key === (settings.userId === 'local' ? 'valor_videos' : `valor_videos_${settings.userId}`)) {
        if (e.newValue) {
          try {
            const parsed = JSON.parse(e.newValue);
            if (Array.isArray(parsed)) {
              rawSetVideos(sanitizeVideoList(parsed.map((v: any) => ({...v, audioTracks: [], subtitleTracks: []})), getUseIdStreamFromStorage()));
            }
          } catch {}
        }
      }
    };
    window.addEventListener('storage', handleStorage);
    return () => window.removeEventListener('storage', handleStorage);
  }, [settings.userId]);
  const reloadCollection = useRef<VideoItem | null>(null);
  const [playingVideoState, rawSetPlayingVideo] = useState<VideoItem | null>(() => {
    try {
      // Clear legacy shared localStorage keys so other tabs/webpages are never hijacked
      try {
        localStorage.removeItem('valor_currently_playing');
        localStorage.removeItem('valor_active_tab');
      } catch {}

      const isReload = (() => {
        try {
          const navEntries = performance.getEntriesByType('navigation');
          if (navEntries.length > 0) {
            return (navEntries[0] as PerformanceNavigationTiming).type === 'reload';
          }
          return (performance as any).navigation?.type === 1;
        } catch {
          return false;
        }
      })();

      if (!isReload) {
        // Fresh navigation / typing URL: start clean on Home/Library, do not auto-jump into player
        try {
          sessionStorage.removeItem('valor_currently_playing');
        } catch {}
        return null;
      }

      // Page reload: keep user in player where they left off
      const saved = sessionStorage.getItem('valor_currently_playing');
      if (saved) {
        const item = JSON.parse(saved);
        if (item && item.id) {
          if (item.id.startsWith('collection-')) {
            reloadCollection.current = item;
            sessionStorage.removeItem('valor_currently_playing');
            return null;
          }
          return item;
        }
      }

      return null;
    } catch (err) {
      console.error('Failed to parse currently playing video:', err);
      return null;
    }
  });

  const [isPlaybackRestoring, setIsPlaybackRestoring] = useState(false);

  const videos = videosState;
  const playingVideo = playingVideoState;

  const setVideos = useCallback((val: VideoItem[] | ((prev: VideoItem[]) => VideoItem[])) => {
    const useIdStream = Boolean(settings.storageMode === 'file' && settings.userId && settings.userId !== 'local' && !settings.userId.startsWith('local_'));
    if (typeof val === 'function') {
      rawSetVideos(prev => sanitizeVideoList(val(prev), useIdStream));
    } else {
      rawSetVideos(sanitizeVideoList(val, useIdStream));
    }
  }, [settings.storageMode, settings.userId]);

  const setPlayingVideo = useCallback((val: VideoItem | null | ((prev: VideoItem | null) => VideoItem | null)) => {
    const useIdStream = Boolean(settings.storageMode === 'file' && settings.userId && settings.userId !== 'local' && !settings.userId.startsWith('local_'));
    if (typeof val === 'function') {
      rawSetPlayingVideo(prev => {
        const res = val(prev);
        return res ? sanitizeVideoItem(res, useIdStream) : null;
      });
    } else {
      rawSetPlayingVideo(val ? sanitizeVideoItem(val, useIdStream) : null);
    }
  }, [settings.storageMode, settings.userId]);
  type DetailsHistoryItem = 
    | { type: 'media'; video: VideoItem }
    | { type: 'actor'; actor: { id: number; name: string; profilePath?: string } };

  const [detailsHistory, setDetailsHistory] = useState<DetailsHistoryItem[]>([]);
  const collections = useCollections(item => {
    setVideos(prev => mergeOrAddVideo(prev, item));
    setPlayingVideo(item);
  }, settings.userId);
  useEffect(() => {
    if (reloadCollection.current) {
      const item = reloadCollection.current;
      const timer = window.setTimeout(() => { reloadCollection.current = null; collections.restore(item); }, 0);
      return () => clearTimeout(timer);
    }
  }, []);

  const [selectedDetailsMedia, setSelectedDetailsMedia] = useState<VideoItem | null>(null);
  const [selectedActor, setSelectedActor] = useState<{ id: number; name: string; profilePath?: string } | null>(null);

  const handleOpenMediaDetails = (video: VideoItem) => {
    setDetailsHistory(prev => [...prev, { type: 'media', video }]);
    setSelectedDetailsMedia(video);
    setSelectedActor(null);
  };

  const handleOpenActorDetails = (actor: { id: number; name: string; profilePath?: string }) => {
    setDetailsHistory(prev => [...prev, { type: 'actor', actor }]);
    setSelectedActor(actor);
    setSelectedDetailsMedia(null);
  };

  const handleCloseDetails = () => {
    setDetailsHistory(prev => {
      if (prev.length <= 1) {
        setSelectedActor(null);
        setSelectedDetailsMedia(null);
        return [];
      }
      const nextHistory = prev.slice(0, -1);
      const top = nextHistory[nextHistory.length - 1];
      if (top.type === 'actor') {
        setSelectedActor(top.actor);
        setSelectedDetailsMedia(null);
      } else {
        setSelectedDetailsMedia(top.video);
        setSelectedActor(null);
      }
      return nextHistory;
    });
  };

  useEffect(() => {
    if (!selectedDetailsMedia && !selectedActor) {
      setDetailsHistory([]);
    }
  }, [selectedDetailsMedia, selectedActor]);
  const [historyViewMode, setHistoryViewMode] = useState<'list' | 'calendar'>('list');
  const [features, setFeatures] = useState(() => featureFlagService.getFeatures());

  useEffect(() => {
    return featureFlagService.subscribe(() => {
      setFeatures({ ...featureFlagService.getFeatures() });
    });
  }, []);

  const [activeTab, setActiveTab] = useState<'home' | 'history' | 'calendar' | 'library' | 'settings' | 'online' | 'vlr' | 'companion' | 'not-found' | 'under-construction'>(() => {
    const urlTab = new URLSearchParams(window.location.search).get('tab');
    if (urlTab) {
      return urlTab as any;
    }
    const saved = sessionStorage.getItem('valor_active_tab');
    if (saved && ['home', 'history', 'calendar', 'library', 'settings', 'online', 'vlr', 'companion', 'not-found', 'under-construction'].includes(saved)) {
      return saved as any;
    }
    return 'home';
  });

  useEffect(() => {
    sessionStorage.setItem('valor_active_tab', activeTab);
  }, [activeTab]);

  useEffect(() => {
    if (isPlaybackRestoring) return;
    if (playingVideo) {
      sessionStorage.setItem('valor_currently_playing', JSON.stringify(playingVideo));
      if (typeof playingVideo.currentTime === 'number') {
        saveMediaTimestamp(playingVideo, playingVideo.currentTime, parseDurationToSeconds(playingVideo.duration), playingVideo.title);
      }
    } else {
      sessionStorage.removeItem('valor_currently_playing');
    }
  }, [playingVideo, isPlaybackRestoring]);

  // Flush media playback position on browser reload / pagehide
  useEffect(() => {
    const handleUnload = () => {
      if (playingVideo && typeof playingVideo.currentTime === 'number') {
        saveMediaTimestamp(playingVideo, playingVideo.currentTime, parseDurationToSeconds(playingVideo.duration), playingVideo.title);
        sessionStorage.setItem('valor_currently_playing', JSON.stringify(playingVideo));
      }
    };
    window.addEventListener('beforeunload', handleUnload);
    window.addEventListener('pagehide', handleUnload);
    return () => {
      window.removeEventListener('beforeunload', handleUnload);
      window.removeEventListener('pagehide', handleUnload);
    };
  }, [playingVideo]);

  const [settingsTab, setSettingsTab] = useState<'general' | 'hotkeys' | 'subtitle' | 'storage' | 'gridOverlay' | 'api' | 'bookmarks' | 'loader' | 'radialMenu' | 'companion'>('general');
  const [uiOverlaySection, setUiOverlaySection] = useState<'gridOverlay' | 'pauseOverlay'>('gridOverlay');
  const [previewExpanded, setPreviewExpanded] = useState(false);
  const [showResetConfirm, setShowResetConfirm] = useState(false);
  const [hoveredHotkey, setHoveredHotkey] = useState<string | null>(null);
  const [isProcessing, setIsProcessing] = useState(false);
  const [processingStep, setProcessingStep] = useState('');
  const [processingUrl, setProcessingUrl] = useState('');
  const [processingTitle, setProcessingTitle] = useState('');

  const renderMockPreviewButton = (key: string) => {
    const iconSize = 14;
    const style = {
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
      borderRadius: '6px',
      height: '28px',
      fontSize: '0.75rem',
      cursor: 'default'
    };

    const value = (settings as any)[key];
    const isNegativeKey = key === 'hideUIOverlays' || key === 'hideVideoName';
    
    let mode = 'enable';
    if (isNegativeKey) {
      if (value === 'disable') mode = 'disable';
      else if (value === true) mode = 'hide';
      else mode = 'enable';
    } else {
      if (value === 'disable') mode = 'disable';
      else if (value === false) mode = 'hide';
      else mode = 'enable';
    }

    let bg = 'rgba(255,255,255,0.06)';
    let border = '1px solid rgba(255,255,255,0.1)';
    let color = 'rgba(255,255,255,0.8)';
    
    if (mode === 'enable') {
      bg = 'rgba(0, 122, 255, 0.15)';
      border = '1px solid rgba(0, 122, 255, 0.3)';
      color = '#007aff';
    } else if (mode === 'hide') {
      bg = 'rgba(255, 159, 10, 0.15)';
      border = '1px solid rgba(255, 159, 10, 0.3)';
      color = '#ff9f0a';
    } else if (mode === 'disable') {
      bg = 'rgba(255, 69, 58, 0.15)';
      border = '1px solid rgba(255, 69, 58, 0.3)';
      color = '#ff453a';
    }

    const mergedStyle = { ...style, background: bg, border: border, color: color };

    switch (key) {
      case 'hideUIOverlays': return <div key={key} style={mergedStyle}><Layers size={iconSize} /></div>;
      case 'hideVideoName': return <div key={key} style={mergedStyle}><Type size={iconSize} /></div>;
      case 'showPlayButton': return <div key={key} style={mergedStyle}><Play size={iconSize} /></div>;
      case 'showTimeDisplay': return <div key={key} style={mergedStyle}><Clock size={iconSize} /></div>;
      case 'showPlayBar': return <div key={key} style={mergedStyle}><Sliders size={iconSize} /></div>;
      case 'showVolumeControl': return <div key={key} style={mergedStyle}><Volume2 size={iconSize} /></div>;
      case 'showFullscreen': return <div key={key} style={mergedStyle}><Maximize size={iconSize} /></div>;
      case 'disableAnimations': return <div key={key} style={mergedStyle}><Zap size={iconSize} /></div>;
      case 'pauseOnFocusChange': return <div key={key} style={mergedStyle}><Coffee size={iconSize} /></div>;
      case 'allowUiSkipping': return <div key={key} style={mergedStyle}><SkipForward size={iconSize} /></div>;
      case 'blockSeekingCompletely': return <div key={key} style={mergedStyle}><Ban size={iconSize} /></div>;
      case 'autoSkipIntroOutro': return <div key={key} style={mergedStyle}><FastForward size={iconSize} /></div>;
      case 'lockModeActive': return <div key={key} style={mergedStyle}><Lock size={iconSize} /></div>;
      default: return null;
    }
  };


  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const fileParam = params.get('file');
    if (fileParam && /^(magnet:|https?:)/i.test(fileParam)) {
      void processRemoteUrl(fileParam);
    } else if (fileParam) {
      const localStreamUrl = `${BACKEND_ORIGIN}/local-video-stream?path=${encodeURIComponent(fileParam)}`;
      processRemoteUrl(localStreamUrl, true);
    }

    // Recovery of online details page
    const detId = params.get('details_id');
    const detTmdbId = params.get('details_tmdb_id');
    const detType = params.get('details_type');
    const detTitle = params.get('details_title');
    const detPoster = params.get('details_poster');
    if (detId && detType) {
      setSelectedDetailsMedia({
        id: detId,
        tmdbId: Number(detTmdbId) || undefined,
        type: detType as any,
        title: detTitle || '',
        posterPath: detPoster || '',
        backdrop_path: ''
      } as any);
      setActiveTab('online');
    }

    const traktCode = params.get('code');
    if (traktCode) {
      const handleTraktAuthReturn = async () => {
        try {
          const authAction = getTraktAuthAction();
          const tokenData = await exchangeTraktCodeForToken(traktCode, BACKEND_ORIGIN);
          const accessToken = tokenData.access_token;
          const refreshToken = tokenData.refresh_token || '';

          if (!accessToken) {
            throw new Error('No access token received from Trakt.tv');
          }

          let traktProfile = null;
          try {
            traktProfile = await fetchTraktUserProfile(accessToken, BACKEND_ORIGIN);
          } catch (profileErr) {
            console.warn('[Trakt PKCE] Could not fetch user profile details:', profileErr);
          }

          const username = traktProfile?.username || '';
          const avatar = traktProfile?.avatarUrl || '';

          setSettings(prev => {
            const updated = {
              ...prev,
              traktAccessToken: accessToken,
              traktRefreshToken: refreshToken,
              traktUsername: username || prev.traktUsername || '',
              traktAvatar: avatar || prev.traktAvatar || ''
            };
            saveSettingsToStorage(updated);
            return updated;
          });

          if (authAction === 'login' && username) {
            setIsAuthModalOpen(false);
            addToast(`Welcome, @${username}! Signed in via Trakt.tv.`, 'success');
          } else {
            addToast(
              username
                ? `Successfully connected to Trakt.tv as @${username}!`
                : 'Successfully connected to Trakt.tv!',
              'success'
            );
          }
        } catch (err: any) {
          console.error('[Trakt PKCE] Error handling Trakt auth return:', err);
          addToast(`Trakt Auth Error: ${err.message || 'Failed to authenticate'}`, 'error');
        } finally {
          clearTraktAuthState();
          const cleanUrl = window.location.pathname + window.location.hash;
          window.history.replaceState({}, document.title, cleanUrl);
        }
      };
      handleTraktAuthReturn();
    }
  }, []);

  // Synchronize selectedDetailsMedia with URL search parameters
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    if (selectedDetailsMedia) {
      params.set('details_id', String(selectedDetailsMedia.id));
      if (selectedDetailsMedia.tmdbId) {
        params.set('details_tmdb_id', String(selectedDetailsMedia.tmdbId));
      } else {
        params.delete('details_tmdb_id');
      }
      params.set('details_type', selectedDetailsMedia.type);
      params.set('details_title', selectedDetailsMedia.title);
      if (selectedDetailsMedia.posterPath) {
        params.set('details_poster', selectedDetailsMedia.posterPath);
      } else {
        params.delete('details_poster');
      }
      window.history.replaceState({}, document.title, `?${params.toString()}`);
    } else if (!playingVideo) {
      params.delete('details_id');
      params.delete('details_tmdb_id');
      params.delete('details_type');
      params.delete('details_title');
      params.delete('details_poster');
      const qs = params.toString();
      window.history.replaceState({}, document.title, qs ? `?${qs}` : window.location.pathname);
    }
  }, [selectedDetailsMedia, playingVideo]);

  useEffect(() => {
    const initData = async () => {
      let loadedSettings = defaultSettings;
      let settingsLoaded = false;
      let loadedVideos: VideoItem[] = [];
      let historyLoaded = false;

      let activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
      if (activeUserId === 'local') {
        const newUserId = 'local_' + Math.random().toString(36).substring(2, 11);
        const oldSettings = localStorage.getItem('valor_settings');
        if (oldSettings) {
          localStorage.setItem(`valor_settings_${newUserId}`, oldSettings);
          localStorage.removeItem('valor_settings');
        }
        const oldVideos = localStorage.getItem('valor_videos');
        if (oldVideos) {
          localStorage.setItem(`valor_videos_${newUserId}`, oldVideos);
          localStorage.removeItem('valor_videos');
        }
        activeUserId = newUserId;
        localStorage.setItem('valor_active_user_id', activeUserId);
      }

      // 0. If using local browser profile, load it immediately and do not let server override it
      if (activeUserId === 'local' || activeUserId.startsWith('local_')) {
        const settingsKey = activeUserId === 'local' ? 'valor_settings' : `valor_settings_${activeUserId}`;
        const saved = localStorage.getItem(settingsKey);
        if (saved) {
          try {
            const parsed = JSON.parse(saved);
            loadedSettings = {
              ...defaultSettings,
              ...parsed,
              userId: activeUserId,
              storageMode: 'localstorage',
              keybinds: { ...defaultSettings.keybinds, ...(parsed.keybinds || {}) },
              subSettings: { ...defaultSettings.subSettings, ...(parsed.subSettings || {}) },
              cacheSettings: { ...defaultSettings.cacheSettings, ...(parsed.cacheSettings || {}) }
            };
            setSettings(loadedSettings);
          } catch {
            loadedSettings = {
              ...defaultSettings,
              userId: activeUserId,
              storageMode: 'localstorage'
            };
            setSettings(loadedSettings);
          }
        } else {
          loadedSettings = {
            ...defaultSettings,
            userId: activeUserId,
            storageMode: 'localstorage'
          };
          setSettings(loadedSettings);
        }
        settingsLoaded = true;
        
        const videosKey = activeUserId === 'local' ? 'valor_videos' : `valor_videos_${activeUserId}`;
        const savedVideos = localStorage.getItem(videosKey);
        if (savedVideos) {
          try {
            const parsed = JSON.parse(savedVideos);
            if (Array.isArray(parsed)) {
              loadedVideos = parsed.map((v: any) => ({
                ...v,
                audioTracks: v.audioTracks || [],
                subtitleTracks: v.subtitleTracks || []
              }));
              setVideos(loadedVideos);
              historyLoaded = true;
            }
          } catch {}
        }
      }

      // 1. If we have a saved active SQLite profile ID, try to load it first
      if (activeUserId && activeUserId !== 'local' && !activeUserId.startsWith('local_')) {
        try {
          const pData = await gqlFetch(`
            query GetProfileData($userId: String!) {
              profile(userId: $userId) {
                settings
                history
              }
            }
          `, { userId: activeUserId });
          const profileData = pData.profile || {};
          const fallbackName = localStorage.getItem('valor_logged_in_username') || '';
          if (profileData && profileData.settings && Object.keys(profileData.settings).length > 0) {
            let savedTheme: string | undefined;
            try { savedTheme = localStorage.getItem(`valor_active_theme_${activeUserId}`) || undefined; } catch {}
            loadedSettings = {
              ...defaultSettings,
              ...profileData.settings,
              theme: savedTheme || profileData.settings.theme || defaultSettings.theme,
              userId: activeUserId,
              profileName: profileData.settings.profileName || fallbackName || 'User',
              storageMode: 'file',
              keybinds: { ...defaultSettings.keybinds, ...(profileData.settings.keybinds || {}) },
              subSettings: { ...defaultSettings.subSettings, ...(profileData.settings.subSettings || {}) },
              cacheSettings: { ...defaultSettings.cacheSettings, ...(profileData.settings.cacheSettings || {}) }
            };
            setSettings(loadedSettings);
            settingsLoaded = true;
          } else {
            const localSaved = localStorage.getItem(`valor_settings_${activeUserId}`);
            if (localSaved) {
              try {
                const parsed = JSON.parse(localSaved);
                loadedSettings = {
                  ...defaultSettings,
                  ...parsed,
                  userId: activeUserId,
                  profileName: parsed.profileName || fallbackName || 'User',
                  storageMode: 'file'
                };
                setSettings(loadedSettings);
                settingsLoaded = true;
              } catch {}
            }
          }
          if (profileData && Array.isArray(profileData.history) && profileData.history.length > 0) {
            loadedVideos = profileData.history.map((v: any) => ({
              ...v,
              audioTracks: v.audioTracks || [],
              subtitleTracks: v.subtitleTracks || []
            }));
            setVideos(loadedVideos);
            historyLoaded = true;
          } else {
            // Check local fallback: if cloud has no history yet, recover from sitting localStorage!
            const localVideos = collectLocalVideos(activeUserId);
            if (localVideos.length > 0) {
              setVideos(localVideos);
              historyLoaded = true;
              syncProfileDataToCloud(activeUserId, { inMemoryVideos: localVideos, currentSettings: loadedSettings }).catch(() => {});
            }
          }
        } catch (e) {
          console.warn('Failed to load profile data from saved local user ID');
        }
      }

      // 2. Fetch server settings to check if server-wide storage is active
      if (!settingsLoaded) {
        try {
          const res = await secureFetch(`${BACKEND_ORIGIN}/api/settings`);
          const serverSettings = await res.json();
          
          if (serverSettings && Object.keys(serverSettings).length > 0) {
            const serverActiveUserId = serverSettings.activeUserId;
            const serverActiveUsername = serverSettings.activeUsername;

            if (serverActiveUserId && serverActiveUserId !== 'local') {
              localStorage.setItem('valor_active_user_id', serverActiveUserId);
              if (serverActiveUsername) {
                localStorage.setItem('valor_logged_in_username', serverActiveUsername);
              }

              // Now fetch the profile data for this serverActiveUserId!
              const pData = await gqlFetch(`
                query GetProfileData($userId: String!) {
                  profile(userId: $userId) {
                    settings
                    history
                  }
                }
              `, { userId: serverActiveUserId });
              const profileData = pData.profile || {};
              if (profileData && profileData.settings) {
                let savedTheme: string | undefined;
                try { savedTheme = localStorage.getItem(`valor_active_theme_${serverActiveUserId}`) || undefined; } catch {}
                loadedSettings = {
                  ...defaultSettings,
                  ...profileData.settings,
                  theme: savedTheme || profileData.settings.theme || defaultSettings.theme,
                  userId: serverActiveUserId,
                  storageMode: 'file',
                  keybinds: { ...defaultSettings.keybinds, ...(profileData.settings.keybinds || {}) },
                  subSettings: { ...defaultSettings.subSettings, ...(profileData.settings.subSettings || {}) },
                  cacheSettings: { ...defaultSettings.cacheSettings, ...(profileData.settings.cacheSettings || {}) }
                };
                setSettings(loadedSettings);
                settingsLoaded = true;
              }
              if (profileData && Array.isArray(profileData.history)) {
                loadedVideos = profileData.history.map((v: any) => ({
                  ...v,
                  audioTracks: v.audioTracks || [],
                  subtitleTracks: v.subtitleTracks || []
                }));
                setVideos(loadedVideos);
                historyLoaded = true;
              }
            } else {
              const storageMode = serverSettings.storageMode || 'localstorage';
              const userId = serverSettings.userId;

              if (storageMode === 'file') {
                if (userId && userId !== 'local' && !userId.startsWith('local_')) {
                  // This is a SQLite user! Fetch their profile data.
                  localStorage.setItem('valor_active_user_id', userId);
                  const pData = await gqlFetch(`
                    query GetProfileData($userId: String!) {
                      profile(userId: $userId) {
                        settings
                        history
                      }
                    }
                  `, { userId });
                  const profileData = pData.profile || {};
                  if (profileData && profileData.settings) {
                    loadedSettings = {
                      ...defaultSettings,
                      ...profileData.settings,
                      userId: userId,
                      storageMode: 'file',
                      keybinds: { ...defaultSettings.keybinds, ...(profileData.settings.keybinds || {}) },
                      subSettings: { ...defaultSettings.subSettings, ...(profileData.settings.subSettings || {}) },
                      cacheSettings: { ...defaultSettings.cacheSettings, ...(profileData.settings.cacheSettings || {}) }
                    };
                    setSettings(loadedSettings);
                    settingsLoaded = true;
                  }
                  if (profileData && Array.isArray(profileData.history)) {
                    loadedVideos = profileData.history.map((v: any) => ({
                      ...v,
                      audioTracks: v.audioTracks || [],
                      subtitleTracks: v.subtitleTracks || []
                    }));
                    setVideos(loadedVideos);
                    historyLoaded = true;
                  }
                } else {
                  // Legacy "Server File" user without a SQLite profile.
                  // Load the server file settings and history directly.
                  loadedSettings = {
                    ...defaultSettings,
                    ...serverSettings,
                    userId: 'local',
                    storageMode: 'file',
                    keybinds: { ...defaultSettings.keybinds, ...(serverSettings.keybinds || {}) },
                    subSettings: { ...defaultSettings.subSettings, ...(serverSettings.subSettings || {}) },
                    cacheSettings: { ...defaultSettings.cacheSettings, ...(serverSettings.cacheSettings || {}) }
                  };
                  setSettings(loadedSettings);
                  settingsLoaded = true;

                  try {
                    const historyRes = await secureFetch(`${BACKEND_ORIGIN}/api/history`);
                    const fileHistory = await historyRes.json();
                    if (Array.isArray(fileHistory)) {
                      loadedVideos = fileHistory.map((v: any) => ({
                        ...v,
                        audioTracks: v.audioTracks || [],
                        subtitleTracks: v.subtitleTracks || []
                      }));
                      setVideos(loadedVideos);
                      historyLoaded = true;
                    }
                  } catch (e) {
                    console.warn('Failed to load history from legacy server file');
                  }
                }
              }
            }
          }
        } catch (e) {
          console.warn('Failed to fetch server settings on startup');
        }
      }

      // 3. Fallback to localStorage if still not loaded
      if (!settingsLoaded) {
        const settingsKey = activeUserId === 'local' ? 'valor_settings' : `valor_settings_${activeUserId}`;
        const saved = localStorage.getItem(settingsKey);
        if (saved) {
          try {
            const parsed = JSON.parse(saved);
            loadedSettings = {
              ...defaultSettings,
              ...parsed,
              keybinds: { ...defaultSettings.keybinds, ...(parsed.keybinds || {}) },
              subSettings: { ...defaultSettings.subSettings, ...(parsed.subSettings || {}) },
              cacheSettings: { ...defaultSettings.cacheSettings, ...(parsed.cacheSettings || {}) }
            };
            setSettings(loadedSettings);
          } catch {}
        }
      }

      // 4. Load history from localStorage if history not loaded
      if (!historyLoaded) {
        const videosKey = activeUserId === 'local' ? 'valor_videos' : `valor_videos_${activeUserId}`;
        const savedVideos = localStorage.getItem(videosKey);
        if (savedVideos) {
          try {
            const parsed = JSON.parse(savedVideos);
            if (Array.isArray(parsed)) {
              loadedVideos = parsed.map((v: any) => ({
                ...v,
                audioTracks: v.audioTracks || [],
                subtitleTracks: v.subtitleTracks || []
              }));
              setVideos(loadedVideos);
            }
          } catch {}
        }
      }
    };

    initData();
  }, []);



  const parseDurationToSeconds = (duration: string | number | undefined): number => {
    if (duration === undefined || duration === null) return 0;
    if (typeof duration === 'number') return duration;
    const clean = String(duration).trim();
    if (!clean || clean.toLowerCase() === 'unknown') return 0;
    if (!isNaN(Number(clean))) {
      return Number(clean);
    }
    const parts = clean.split(':').map(Number);
    if (parts.some(isNaN)) return 0;
    if (parts.length === 2) {
      return parts[0] * 60 + parts[1];
    }
    if (parts.length === 3) {
      return parts[0] * 3600 + parts[1] * 60 + parts[2];
    }
    return 0;
  };

  const formatTime = (secs: number | string | undefined) => {
    const num = typeof secs === 'number' ? secs : parseDurationToSeconds(secs);
    if (isNaN(num) || num < 0) return '0:00';
    const rounded = Math.round(num);
    const h = Math.floor(rounded / 3600);
    const m = Math.floor((rounded % 3600) / 60);
    const s = Math.floor(rounded % 60);
    const sStr = s.toString().padStart(2, '0');
    if (h > 0) {
      const mStr = m.toString().padStart(2, '0');
      return `${h}:${mStr}:${sStr}`;
    }
    return `${m}:${sStr}`;
  };

  const isInstantlyPlayable = (video: VideoItem): boolean => {
    if (video.type === 'local') return true;
    if (video.type === 'url') return true;
    if (video.type === 'online_movie' || video.type === 'online_tv' || video.type === 'online_anime') return true;
    if (video.localFilePath) return true;
    if ((video as any).hasHandle) return true;
    if (video.file) {
      try {
        video.file.slice(0, 1);
        return true;
      } catch (e) {
        return false;
      }
    }
    return false;
  };

  const getVideoIdentity = (
    itemOrTitle: string | Partial<VideoItem>,
    sourceHint?: 'local' | 'remote' | 'online' | Partial<VideoItem>
  ): string => {
    let title = '';
    let source: 'local' | 'remote' | 'online' = 'local';

    if (typeof itemOrTitle === 'string') {
      title = itemOrTitle;
      if (typeof sourceHint === 'string') {
        source = sourceHint;
      } else if (sourceHint && typeof sourceHint === 'object') {
        source = getVideoSourceType(sourceHint);
      }
    } else if (itemOrTitle) {
      if (itemOrTitle.id?.startsWith('collection-')) return itemOrTitle.id;
      title = itemOrTitle.title || '';
      if (typeof sourceHint === 'string') {
        source = sourceHint;
      } else {
        source = getVideoSourceType(itemOrTitle);
      }
    }

    const info = classifyVideoTitle(title);
    let baseKey = '';
    if (info.type === 'series' && info.season !== undefined && info.episode !== undefined) {
      const cleanSeries = info.seriesTitle ? info.seriesTitle.toLowerCase().trim() : info.displayTitle.toLowerCase().trim();
      baseKey = `series:${cleanSeries}:s${info.season.toString().padStart(2, '0')}e${info.episode.toString().padStart(2, '0')}`;
    } else {
      baseKey = `movie:${info.displayTitle.toLowerCase().trim()}`;
    }
    return `${source}:${baseKey}`;
  };

  const mergeOrAddVideo = (prev: VideoItem[], newItem: VideoItem): VideoItem[] => {
    const itemWithSource: VideoItem = {
      ...newItem,
      sourceType: newItem.sourceType || getVideoSourceType(newItem)
    };
    const newIdentity = getVideoIdentity(itemWithSource);
    const existingIndex = prev.findIndex(v => getVideoIdentity(v) === newIdentity);
    const nowIso = new Date().toISOString();

    if (existingIndex !== -1) {
      const existing = prev[existingIndex];
      const merged: VideoItem = {
        ...existing,
        ...itemWithSource,
        id: existing.id,
        sourceType: itemWithSource.sourceType,
        currentTime: existing.currentTime || itemWithSource.currentTime || 0,
        lastPlayedDate: nowIso,
        playedDates: Array.from(new Set([...(existing.playedDates || []), nowIso])),
        rating: existing.rating || itemWithSource.rating,
        totalTimeWatched: existing.totalTimeWatched || itemWithSource.totalTimeWatched || 0,
        timeToFinish: existing.timeToFinish || itemWithSource.timeToFinish
      };
      
      const filtered = prev.filter((_, idx) => idx !== existingIndex);
      return [merged, ...filtered];
    } else {
      const initItem: VideoItem = {
        ...itemWithSource,
        lastPlayedDate: nowIso,
        playedDates: [nowIso]
      };
      const filtered = (itemWithSource.url && itemWithSource.url.trim() !== '')
        ? prev.filter(v => v.url !== itemWithSource.url || getVideoSourceType(v) !== itemWithSource.sourceType)
        : prev;
      return [initItem, ...filtered];
    }
  };

  // Selector Form states
  const [isDragActive, setIsDragActive] = useState(false);
  const [videoUrl, setVideoUrl] = useState('');

  const fileInputRef = useRef<HTMLInputElement>(null);
  const historyVideoInputRef = useRef<HTMLInputElement>(null);
  const pendingLocalReassociateIdRef = useRef<string | null>(null);
  const isPickerOpenRef = useRef(false);

  // ── Multi-file playlist ──────────────────────────────────────────────────
  const {
    playlist,
    setPlaylist,
    allPlaylists,
    addItems: addPlaylistItems,
    setIndex: setPlaylistIndex,
    nextIndex: playlistNextIndex,
    prevIndex: playlistPrevIndex,
    removeItem: removePlaylistItem,
    clearAll: clearPlaylist,
    markError: markPlaylistError,
    updateSavedTime: updatePlaylistSavedTime,
    reorderItem: reorderPlaylistItem,
    loadFolderPlaylist,
    switchPlaylist,
    renamePlaylist,
    deletePlaylist,
    createNewPlaylist,
    locateFile,
    resolveItemFile,
    persist: persistPlaylist,
  } = usePlaylist();

  const [showPlaylistPanel, setShowPlaylistPanel] = useState(false);
  const [isFilesAccessExpired, setIsFilesAccessExpired] = useState(false);
  const restoreAttemptedRef = useRef(false);

  // Check if a local collection / media is currently loaded in the local player
  const isCollectionLoaded = Boolean(
    playingVideo &&
    !playingVideo.isRemote &&
    (playlist.items.length > 0 || playingVideo.file || (playingVideo as any).hasHandle || playingVideo.type === 'local')
  );

  // Save playback position and playlist state to persistent storage
  const handleSavePlaybackAndPlaylist = useCallback(() => {
    if (playingVideo) {
      const pos = typeof playingVideo.currentTime === 'number' ? playingVideo.currentTime : 0;
      saveMediaTimestamp(playingVideo, pos, parseDurationToSeconds(playingVideo.duration), playingVideo.title);
      try {
        sessionStorage.setItem('valor_currently_playing', JSON.stringify({
          ...playingVideo,
          currentTime: pos,
        }));
      } catch {}
    }
    if (playlist && playlist.items && playlist.items.length > 0) {
      try {
        const stored = stateToStored(playlist);
        savePlaylistToStore(stored);
      } catch {}
    }
  }, [playingVideo, playlist]);

  // Reload guard hook: intercepts F5, Ctrl+R, beforeunload, pagehide, visibilitychange
  const {
    showModal: showReloadModal,
    dismissModal: handleDismissReloadModal,
    reloadAnyway: handleReloadAnyway,
  } = useReloadGuard({
    isCollectionLoaded,
    onSaveState: handleSavePlaybackAndPlaylist,
  });

  // Switch token: stale async loads see a different token and bail out
  const switchTokenRef = useRef(0);
  // Drop "play now vs queue" prompt state
  const [pendingDropFiles, setPendingDropFiles] = useState<{ items: PlaylistItem[]; onPlayNow: () => void; onAddToQueue: () => void } | null>(null);
  const lastHistorySyncTimeRef = useRef<number>(0);
  const historySyncTimeoutRef = useRef<any>(null);
  const saveTimeoutRef = useRef<any>(null);
  const loadedVideosUserIdRef = useRef<string | null>(localStorage.getItem('valor_active_user_id') || 'local');
  const settingsScrollRef = useRef<HTMLDivElement>(null);


  const [listeningKeyFor, setListeningKeyFor] = useState<keyof typeof defaultSettings.keybinds | null>(null);
  const [availableProfiles, setAvailableProfiles] = useState<any[]>([]);
  
  // Toast notifications state
  const [toasts, setToasts] = useState<{ 
    id: string; 
    title: string; 
    text: string; 
    type: 'success' | 'error' | 'warning'; 
    duration: number; 
    timeLeft: number; 
    isPaused: boolean 
  }[]>([]);
  
  const addToast = useCallback((text: string, type: 'success' | 'error' | 'warning' = 'success', actionOrMessage?: { actionLabel: string; onAction: () => void } | string) => {
    const id = Math.random().toString(36).substring(2, 9);
    const title = type === 'success' ? 'Changes saved' : type === 'error' ? 'Error' : 'Warning';
    const durationMs = (settingsRef.current.toastDuration || 4.0) * 1000;
    const action = typeof actionOrMessage === 'object' && actionOrMessage !== null ? actionOrMessage : undefined;
    const displayText = typeof actionOrMessage === 'string' ? actionOrMessage : text;
    setToasts(prev => [...prev, { 
      id, 
      title, 
      text: displayText, 
      type, 
      duration: durationMs, 
      timeLeft: durationMs, 
      isPaused: false,
      actionLabel: action?.actionLabel,
      onAction: action?.onAction
    } as any]);
  }, []);

  useEffect(() => {
    (window as any)._onShowMediaDetails = (video: VideoItem) => {
      handleOpenMediaDetails(video);
    };
    (window as any)._onRateCalendarVideo = (video: VideoItem, rating: number) => {
      handleUpdateVideo((prev) => ({ ...prev, rating }), false, video.id, true);
      if (settings.traktAccessToken) {
        syncTraktRating(video, rating, settings.traktAccessToken).then((res) => {
          if (res.ok) {
            addToast(`Trakt Rating: Synced ${rating <= 5 ? rating * 2 : rating}/10`, 'success');
          }
        }).catch(() => {});
      }
    };
    (window as any)._onDeleteCalendarVideo = (video: VideoItem) => {
      const mockEvent = { stopPropagation: () => {} } as any;
      handleRemoveVideo(video.id, mockEvent);
    };
    return () => {
      delete (window as any)._onShowMediaDetails;
      delete (window as any)._onRateCalendarVideo;
      delete (window as any)._onDeleteCalendarVideo;
    };
  }, [playingVideo, videos]);

  useEffect(() => {
    const interval = setInterval(() => {
      setToasts(prev => {
        let hasChanges = false;
        const next = prev.map(t => {
          if (t.isPaused) return t;
          hasChanges = true;
          return { ...t, timeLeft: Math.max(0, t.timeLeft - 100) };
        }).filter(t => t.timeLeft > 0);
        return hasChanges ? next : prev;
      });
    }, 100);
    return () => clearInterval(interval);
  }, []);

  const showProfileStatus = useCallback((text: string, type: 'success' | 'error' | 'warning') => {
    addToast(text, type);
  }, [addToast]);

  // Global Scroll Direction Detection for Floating Handle Animation
  useEffect(() => {
    const lastScrollY = new WeakMap<Element, number>();

    const handleScroll = (e: Event) => {
      const target = (e.target === document ? document.documentElement : e.target) as HTMLElement;
      if (!target || typeof target.scrollTop !== 'number') return;
      
      const prev = lastScrollY.get(target) ?? target.scrollTop;
      const current = target.scrollTop;
      const diff = current - prev;
      
      if (Math.abs(diff) > 2) {
        const dir = diff > 0 ? 'down' : 'up';
        if (target.getAttribute('data-scroll-dir') !== dir) {
          target.setAttribute('data-scroll-dir', dir);
        }
        lastScrollY.set(target, current);
      }
    };

    window.addEventListener('scroll', handleScroll, { capture: true, passive: true });
    return () => window.removeEventListener('scroll', handleScroll, { capture: true });
  }, []);

  // Auth (Login / Signup) modal state
  const [isAuthModalOpen, setIsAuthModalOpen] = useState(false);
  const [authModalTab, setAuthModalTab] = useState<'login' | 'signup'>('login');
  const [authName, setAuthName] = useState('');
  const [authUsername, setAuthUsername] = useState('');
  const [authPassword, setAuthPassword] = useState('');
  const [authError, setAuthError] = useState('');
  const [selectedProfileForLogin, setSelectedProfileForLogin] = useState<any | null>(null);
  const [onAuthSuccess, setOnAuthSuccess] = useState<((userId: string) => void) | null>(null);

  // Delete profile modal state
  const [isDeleteModalOpen, setIsDeleteModalOpen] = useState(false);
  const [deleteTargetProfile, setDeleteTargetProfile] = useState<any | null>(null);

  // Direct Profile Creation Modal (directly in settings, bypassing onboarding)
  const [isCreateProfileModalOpen, setIsCreateProfileModalOpen] = useState(false);
  const [createProfileType, setCreateProfileType] = useState<'local' | 'cloud'>('local');
  const [newProfileName, setNewProfileName] = useState('');
  const [newProfileUsername, setNewProfileUsername] = useState('');
  const [newProfilePassword, setNewProfilePassword] = useState('');
  const [createProfileError, setCreateProfileError] = useState('');
  const [deleteConfirmText, setDeleteConfirmText] = useState('');

  // Remove profile (hide from switcher) state
  const [isRemoveModalOpen, setIsRemoveModalOpen] = useState(false);
  const [removeTargetProfile, setRemoveTargetProfile] = useState<any | null>(null);
  const [removePasswordText, setRemovePasswordText] = useState('');
  const [removeError, setRemoveError] = useState('');

  // Rewatch Confirmation Modal state
  const [isRewatchModalOpen, setIsRewatchModalOpen] = useState(false);
  const [rewatchVideoTarget, setRewatchVideoTarget] = useState<VideoItem | null>(null);
  const [hiddenProfileIds, setHiddenProfileIds] = useState<string[]>(() => {
    try {
      const saved = localStorage.getItem('valor_hidden_profile_ids');
      return saved ? JSON.parse(saved) : [];
    } catch {
      return [];
    }
  });

  const openAuthModal = (tab: 'login' | 'signup', targetProfile?: any, onSuccess?: (userId: string) => void) => {
    setAuthModalTab(tab);
    setSelectedProfileForLogin(targetProfile || null);
    setAuthError('');
    setOnAuthSuccess(() => onSuccess || null);
    setIsAuthModalOpen(true);
  };

  const secureFetch = useCallback(async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
    const ipBlockedUntil = localStorage.getItem('valor_ip_blocked_until');
    const accountLockedUntil = localStorage.getItem('valor_account_locked_until');
    const now = Date.now();
    
    if (ipBlockedUntil && new Date(ipBlockedUntil).getTime() > now) {
      const msg = `IP blocked until ${new Date(ipBlockedUntil).toLocaleString()}`;
      showProfileStatus(msg, 'error');
      throw new Error(msg);
    }
    
    if (accountLockedUntil && new Date(accountLockedUntil).getTime() > now) {
      const msg = `Account locked until ${new Date(accountLockedUntil).toLocaleString()}`;
      showProfileStatus(msg, 'error');
      throw new Error(msg);
    }
    
    const response = await fetch(input, init);
    
    if (response.status === 403) {
      try {
        const clone = response.clone();
        const data = await clone.json();
        if (data.blockedUntil) {
          localStorage.setItem('valor_ip_blocked_until', data.blockedUntil);
          showProfileStatus(`IP blocked until ${new Date(data.blockedUntil).toLocaleString()}`, 'error');
        }
        if (data.lockedUntil) {
          localStorage.setItem('valor_account_locked_until', data.lockedUntil);
          showProfileStatus(`Account locked until ${new Date(data.lockedUntil).toLocaleString()}`, 'error');
        }
      } catch (e) {}
    }
    
    return response;
  }, [showProfileStatus]);

  const gqlFetch = useCallback(async (query: string, variables: any = {}) => {
    try {
      const response = await secureFetch(`${BACKEND_ORIGIN}/api/graphql`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ query, variables })
      });
      const result = await response.json();
      if (result.errors) {
        throw new Error(result.errors[0].message);
      }
      return result.data;
    } catch (err: any) {
      console.error('GraphQL Fetch Error:', err.message);
      throw err;
    }
  }, [secureFetch]);

  const handleSwitchProfile = (p: any) => {
    const isServer = p.userId && !p.userId.startsWith('local_') && p.userId !== 'local';
    if (isServer) {
      if (p.hasPassword === false) {
        // Direct switch for server profile without password
        localStorage.setItem('valor_active_user_id', p.userId);
        if (p.username) localStorage.setItem('valor_logged_in_username', p.username);
        setSettings(prev => ({
          ...prev,
          userId: p.userId,
          profileName: p.name || prev.profileName,
          storageMode: 'file',
          experienceMode: 'cloud'
        }));
        (async () => {
          try {
            const pData = await gqlFetch(`
              query GetProfileData($userId: String!) {
                profile(userId: $userId) { settings history }
              }
            `, { userId: p.userId });
            const profileData = pData.profile || {};
            if (profileData.settings) {
              setSettings(prev => ({ ...prev, ...profileData.settings, userId: p.userId, storageMode: 'file' }));
            }
            if (Array.isArray(profileData.history) && profileData.history.length > 0) {
              setVideos(profileData.history);
            } else {
              const localVideos = collectLocalVideos(p.userId);
              if (localVideos.length > 0) {
                setVideos(localVideos);
                syncProfileDataToCloud(p.userId, { inMemoryVideos: localVideos }).catch(() => {});
              }
            }
          } catch {}
        })();
        addToast(`Switched to profile: ${p.name || p.userId}`, 'success');
      } else {
        openAuthModal('login', p);
      }
    } else {
      localStorage.setItem('valor_active_user_id', p.userId);
      const settingsKey = p.userId === 'local' ? 'valor_settings' : `valor_settings_${p.userId}`;
      const videosKey = p.userId === 'local' ? 'valor_videos' : `valor_videos_${p.userId}`;
      const savedSettings = localStorage.getItem(settingsKey);
      if (savedSettings) {
        try { setSettings(prev => ({ ...prev, ...JSON.parse(savedSettings), userId: p.userId, storageMode: 'localstorage', experienceMode: 'local' })); } catch {}
      } else {
        setSettings(prev => ({ ...prev, userId: p.userId, profileName: p.name || 'Local Profile', storageMode: 'localstorage', experienceMode: 'local' }));
      }
      const savedVideos = localStorage.getItem(videosKey);
      if (savedVideos) {
        try { setVideos(JSON.parse(savedVideos)); } catch {}
      }
      addToast(`Switched to profile: ${p.name || p.userId}`, 'success');
    }
  };

  const fetchProfiles = async () => {
    try {
      const loggedInUsername = localStorage.getItem('valor_logged_in_username') || undefined;
      const data = await gqlFetch(`
        query GetProfiles($username: String) {
          profiles(username: $username) {
            userId
            name
            username
            hasPassword
            createdAt
          }
        }
      `, { username: loggedInUsername });
      const serverList = data.profiles || [];
      
      // Load local profiles list from localStorage
      let localProfiles = [];
      try {
        const localSaved = localStorage.getItem('valor_local_profiles');
        if (localSaved) {
          localProfiles = JSON.parse(localSaved);
        }
      } catch {}

      // If user is logged into cloud or server profiles exist, clean up ghost local profile duplicates
      const activeUserIdNow = localStorage.getItem('valor_active_user_id') || 'local';
      const isCloudNow = activeUserIdNow !== 'local' && !activeUserIdNow.startsWith('local_');
      if (isCloudNow || serverList.length > 0) {
        localProfiles = localProfiles.filter((p: any) => 
          p.userId !== 'local' && 
          p.name !== 'Local Profile' && 
          p.name !== 'Local profile' &&
          p.name !== 'local' &&
          !serverList.some((sp: any) => sp.userId === p.userId || sp.name === p.name)
        );
        localStorage.setItem('valor_local_profiles', JSON.stringify(localProfiles));
      }
      
      const combined = [...localProfiles, ...serverList];
      setAvailableProfiles(combined);
      
      // Auto-select if there is exactly 1 profile on the server and no profile is currently active
      const activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
      if (combined.length === 1 && activeUserId === 'local') {
        const singleProfile = combined[0];
        localStorage.setItem('valor_active_user_id', singleProfile.userId);
        
        try {
          // If the single profile is server profile, load via GraphQL
          if (singleProfile.userId !== 'local' && !singleProfile.userId.startsWith('local_')) {
            const pData = await gqlFetch(`
              query GetProfileData($userId: String!) {
                profile(userId: $userId) {
                  settings
                  history
                }
              }
            `, { userId: singleProfile.userId });
            const profileData = pData.profile || {};
            
            setSettings(() => {
              const updated = {
                ...defaultSettings,
                ...(profileData.settings || {}),
                userId: singleProfile.userId,
                storageMode: 'file',
                isOnboarded: true
              };
              saveSettingsToStorage(updated);
              return updated;
            });
            
            if (profileData && Array.isArray(profileData.history)) {
              setVideos(profileData.history.map((v: any) => ({
                ...v,
                audioTracks: v.audioTracks || [],
                subtitleTracks: v.subtitleTracks || []
              })));
            }
            
            showProfileStatus(`Auto-selected server profile: ${singleProfile.name}`, 'success');
          } else {
            // Local profile auto-selection
            const settingsKey = singleProfile.userId === 'local' ? 'valor_settings' : `valor_settings_${singleProfile.userId}`;
            const videosKey = singleProfile.userId === 'local' ? 'valor_videos' : `valor_videos_${singleProfile.userId}`;
            
            const saved = localStorage.getItem(settingsKey);
            if (saved) {
              setSettings({ ...defaultSettings, ...JSON.parse(saved), userId: singleProfile.userId, storageMode: 'localstorage', isOnboarded: true });
            }
            const savedVideos = localStorage.getItem(videosKey);
            if (savedVideos) {
              setVideos(JSON.parse(savedVideos));
            }
            showProfileStatus(`Auto-selected local profile: ${singleProfile.name}`, 'success');
          }
        } catch (e) {
          console.warn('Failed to auto-select single profile data:', e);
        }
      }
    } catch (e) {
      console.warn('Failed to fetch profiles:', e);
    }
  };

  useEffect(() => {
    fetchProfiles();
  }, []);

  useEffect(() => {
    const onThemeChanged = (e: any) => {
      const nextTheme = e?.detail?.theme;
      if (typeof nextTheme === 'string' && nextTheme) {
        setSettings(prev => {
          const updated = { ...prev, theme: nextTheme };
          saveSettingsToStorage(updated);
          return updated;
        });
      }
    };
    window.addEventListener('valor-theme-changed', onThemeChanged);
    return () => window.removeEventListener('valor-theme-changed', onThemeChanged);
  }, []);

  useEffect(() => {
    const applyThemeAndAccent = () => {
      const params = new URLSearchParams(window.location.search);
      const urlTheme = params.get('theme');
      const urlAccent = params.get('accent');
      let savedTheme: string | null = null;
      let savedAccent: string | null = null;
      try {
        savedTheme = localStorage.getItem(`valor_active_theme_${settings.userId || 'local'}`);
        savedAccent = localStorage.getItem('valor_active_accent');
      } catch {}
      const theme = (urlTheme && !urlTheme.startsWith('{') ? urlTheme : null) || savedTheme || settings.theme || 'oled-black';
      document.documentElement.setAttribute('data-theme', theme);
      const metaTheme = document.querySelector('meta[name="theme-color"]');
      if (metaTheme) {
        metaTheme.setAttribute('content', (theme === 'black-ops' || theme === 'oled' || theme === 'oled-black') ? '#000000' : (theme === 'soft-paper' ? '#ECE7DD' : '#0F1217'));
      }
      const accent = [defaultTheme,'black-ops','oled','black','black-and-white'].includes(theme) ? '#e50914' : urlAccent || settings.accentColor || savedAccent || '';
      const rootStyle = document.documentElement.style;
      if (accent && /^#[0-9a-f]{3,8}$/i.test(accent.trim())) {
        const hex = accent.trim();
        rootStyle.setProperty('--ac', hex);
        rootStyle.setProperty('--accent', hex);
        rootStyle.setProperty('--accent-color', hex);
        rootStyle.setProperty('--accent-fill', hex);
        rootStyle.setProperty('--player-accent', hex);
        rootStyle.setProperty('--focus-ring', hex);
        rootStyle.setProperty('--btn-base-color', hex);
        rootStyle.setProperty('--accent-soft', `${hex}26`);
      } else {
        ['--ac', '--accent', '--accent-color', '--accent-fill', '--player-accent', '--focus-ring', '--btn-base-color', '--accent-soft']
          .forEach((prop) => rootStyle.removeProperty(prop));
      }
    };
    applyThemeAndAccent();
    window.addEventListener('valor-theme-changed', applyThemeAndAccent);
    return () => window.removeEventListener('valor-theme-changed', applyThemeAndAccent);
  }, [settings.theme, settings.accentColor, settings.userId]);

  const storageProvider = useMemo(() => {
    if (settings.storageMode === 'file' && settings.userId && settings.userId !== 'local' && !settings.userId.startsWith('local_')) {
      return new GraphQLStorageProvider(settings.userId, gqlFetch);
    }
    return new LocalIndexedDBProvider();
  }, [settings.storageMode, settings.userId, gqlFetch]);

  useEffect(() => {
    let active = true;
    const loadFromProvider = async () => {
      try {
        
        // 1. Load latest settings (preserve localStorage theme for the active profile if provider has none)
        const loadedSettings = await storageProvider.getSettings(defaultSettings);
        if (active && loadedSettings) {
          setSettings(prev => {
            const key = prev.userId === 'local' ? 'valor_settings' : `valor_settings_${prev.userId}`;
            let localTheme: string | undefined;
            try {
              const raw = localStorage.getItem(key);
              localTheme = localStorage.getItem(`valor_active_theme_${prev.userId || 'local'}`) ||
                (raw ? JSON.parse(raw)?.theme : undefined);
            } catch {}
            const merged = {
              ...prev,
              ...loadedSettings,
              theme: localTheme || loadedSettings.theme || prev.theme,
            };
            try {
              localStorage.setItem(key, JSON.stringify(merged));
            } catch {}
            return merged;
          });
        }

        // 2. Load latest history
        let effectiveHistory = await storageProvider.getHistory();
        if ((!effectiveHistory || effectiveHistory.length === 0) && active) {
          // If provider returned 0 history, recover any sitting local history and sync to cloud!
          const localVideos = collectLocalVideos(settings.userId);
          if (localVideos.length > 0) {
            effectiveHistory = localVideos;
            syncProfileDataToCloud(settings.userId, { inMemoryVideos: localVideos, currentSettings: loadedSettings }).catch(() => {});
          }
        }

        if (active && effectiveHistory && effectiveHistory.length > 0) {
          setVideos(effectiveHistory);
          loadedVideosUserIdRef.current = settings.userId;

          // 3. Recover currently playing video with full path and metadata (per-tab)
          const currentlyPlaying = sessionStorage.getItem('valor_currently_playing');
          if (currentlyPlaying) {
            try {
              let videoObj = JSON.parse(currentlyPlaying) as VideoItem;
              
              // Try to find a match in the loaded history
              const matched = effectiveHistory.find(h => h.id === videoObj.id || h.title === videoObj.title);
              if (matched) {
                const useIdStream = (loadedSettings?.storageMode === 'file' || settings.storageMode === 'file');
                const storedPos = getMediaTimestamp(videoObj);
                const resolvedTime = (storedPos > 0 && (!videoObj.currentTime || storedPos > videoObj.currentTime))
                  ? storedPos
                  : (videoObj.currentTime !== undefined ? videoObj.currentTime : matched.currentTime);
                const merged = {
                  ...videoObj,
                  ...matched,
                  file: videoObj.file || matched.file,
                  currentTime: resolvedTime
                };
                videoObj = sanitizeVideoItem(merged, useIdStream);
              } else {
                const storedPos = getMediaTimestamp(videoObj);
                if (storedPos > 0 && (!videoObj.currentTime || storedPos > videoObj.currentTime)) {
                  videoObj = { ...videoObj, currentTime: storedPos };
                }
              }
              
              // If it's a local file and still using a blob URL (no localFilePath), try to recover from IndexedDB handle
              let hasHandle = false;
              if (videoObj.type === 'local' && !videoObj.localFilePath && (!videoObj.url || videoObj.url.startsWith('blob:'))) {
                const handle = await getFileHandle(videoObj.id);
                if (handle) {
                  hasHandle = true;
                  const options = { mode: 'read' as const };
                  try {
                    if ((await (handle as any).queryPermission(options)) === 'granted') {
                      const file = await handle.getFile();
                      const newBlobUrl = URL.createObjectURL(file);
                      videoObj = {
                        ...videoObj,
                        file,
                        url: newBlobUrl
                      };
                    }
                  } catch (e) {
                    console.error('[Recovery] Failed to query permission on load:', e);
                  }
                }
              }
              
              if (active) {
                rawSetPlayingVideo(current => {
                  const isFileObj = (obj: any): obj is File => obj instanceof File || (obj && typeof obj.size === 'number' && typeof obj.slice === 'function');
                  if (current && (isFileObj(current.file) || current.url !== videoObj.url)) {
                    return current;
                  }
                  if (videoObj.type === 'local' && !videoObj.localFilePath && (!isFileObj(videoObj.file) || !videoObj.url || videoObj.url.startsWith('blob:'))) {
                    if (hasHandle) {
                      return {
                        ...videoObj,
                        hasHandle: true
                      };
                    }
                    // No handle in IndexedDB, but still keep the video so the player's
                    // lock overlay can let the user re-select the file via onReassociate.
                    return videoObj;
                  }
                  return videoObj;
                });
              }
            } catch (err) {
              console.error('[Recovery] Failed to restore playing video:', err);
            }
          }
        }
      } catch (err) {
        console.error('[StorageProvider] Failed to load data:', err);
      } finally {
        if (active) {
          setIsPlaybackRestoring(false);
        }
      }
    };

    loadFromProvider();

    return () => {
      active = false;
    };
  }, [storageProvider]);

  const saveSettingsToStorage = async (state: typeof defaultSettings) => {
    const settingsKey = state.userId === 'local' || !state.userId ? 'valor_settings' : `valor_settings_${state.userId}`;

    if (!state.saveSettings) {
      localStorage.removeItem(settingsKey);
      return;
    }

    const stateToSave = { ...state };
    if (!state.saveTrackPreferences) {
      stateToSave.defaultAudio = defaultSettings.defaultAudio;
      stateToSave.defaultSub = defaultSettings.defaultSub;
    }
    if (!state.saveHistory) {
      stateToSave.historyLimit = defaultSettings.historyLimit;
      stateToSave.historySaveInterval = defaultSettings.historySaveInterval;
    }

    await storageProvider.saveSettings(stateToSave);
  };

  const handleExportData = () => {
    let csvContent = 'DataType,RecordId,Property,Value,ExtraDetails\n';

    Object.entries(settings).forEach(([key, val]) => {
      if (typeof val === 'object' && val !== null) {
        Object.entries(val).forEach(([subKey, subVal]) => {
          csvContent += `Setting,${key}.${subKey},value,"${String(subVal).replace(/"/g, '""')}",\n`;
        });
      } else {
        csvContent += `Setting,${key},value,"${String(val).replace(/"/g, '""')}",\n`;
      }
    });

    videos.forEach(v => {
      csvContent += `History,${v.id},title,"${(v.title || '').replace(/"/g, '""')}",\n`;
      csvContent += `History,${v.id},url,"${(v.url || '').replace(/"/g, '""')}",\n`;
      csvContent += `History,${v.id},type,"${(v.type || '').replace(/"/g, '""')}",\n`;
      csvContent += `History,${v.id},fileName,"${(v.fileName || '').replace(/"/g, '""')}",\n`;
      csvContent += `History,${v.id},duration,"${v.duration || ''}",\n`;
      csvContent += `History,${v.id},currentTime,"${v.currentTime || ''}",\n`;
      csvContent += `History,${v.id},lastPlayedDate,"${v.lastPlayedDate || ''}",\n`;
      csvContent += `History,${v.id},totalTimeWatched,"${(v as any).totalTimeWatched || ''}",\n`;
      csvContent += `History,${v.id},rating,"${(v as any).rating || ''}",\n`;
      csvContent += `History,${v.id},timeToFinish,"${(v as any).timeToFinish || ''}",\n`;
      csvContent += `History,${v.id},localFilePath,"${((v as any).localFilePath || '').replace(/"/g, '""')}",\n`;
      csvContent += `History,${v.id},playedDates,"${(JSON.stringify((v as any).playedDates || [])).replace(/"/g, '""')}",\n`;

      if (v.bookmarks && Array.isArray(v.bookmarks)) {
        v.bookmarks.forEach(bm => {
          csvContent += `Bookmark,${v.id},bookmarkId,"${bm.id}","Time: ${bm.time} | EndTime: ${bm.endTime || ''} | Label: ${(bm.label || '').replace(/"/g, '""')} | Intro: ${bm.isIntro || false} | Outro: ${bm.isOutro || false} | Skip: ${bm.skipEnabled || false}"\n`;
        });
      }
    });

    const blob = new Blob([csvContent], { type: 'text/csv;charset=utf-8;' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.setAttribute('href', url);
    link.setAttribute('download', `valor_export_${settings.userId}_${new Date().toISOString().slice(0, 10)}.csv`);
    document.body.appendChild(link);
    link.click();
    document.body.removeChild(link);
    
    addToast('Data successfully exported to CSV!', 'success');
  };

  // Keybind rebinder event listener
  useEffect(() => {
    if (!listeningKeyFor) return;

    const handleKeyBind = (e: KeyboardEvent) => {
      e.preventDefault();
      const pressedKey = e.key;

      setSettings((prev: typeof defaultSettings) => {
        if (!listeningKeyFor) return prev;
        const updated = {
          ...prev,
          keybinds: {
            ...prev.keybinds,
            [listeningKeyFor]: pressedKey
          }
        };
        saveSettingsToStorage(updated);
        return updated;
      });
      setListeningKeyFor(null);
    };

    const handleMouseBind = (e: MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      let pressedKey = '';
      if (e.button === 0) pressedKey = 'leftclick';
      else if (e.button === 1) pressedKey = 'middleclick';
      else if (e.button === 2) pressedKey = 'rightclick';
      else return;

      setSettings((prev: typeof defaultSettings) => {
        if (!listeningKeyFor) return prev;
        const updated = {
          ...prev,
          keybinds: {
            ...prev.keybinds,
            [listeningKeyFor]: pressedKey
          }
        };
        saveSettingsToStorage(updated);
        return updated;
      });
      setListeningKeyFor(null);
    };

    const handleContextMenu = (e: Event) => {
      e.preventDefault();
      e.stopPropagation();
    };

    window.addEventListener('keydown', handleKeyBind);
    window.addEventListener('mousedown', handleMouseBind);
    window.addEventListener('contextmenu', handleContextMenu);
    return () => {
      window.removeEventListener('keydown', handleKeyBind);
      window.removeEventListener('mousedown', handleMouseBind);
      window.removeEventListener('contextmenu', handleContextMenu);
    };
  }, [listeningKeyFor]);

  const handleResetSettings = () => {
    setSettings(defaultSettings);
    saveSettingsToStorage(defaultSettings);
  };

  const handleDefaultLangChange = (field: keyof typeof defaultSettings, val: any) => {
    setSettings((prev: typeof defaultSettings) => {
      const updated = {
        ...prev,
        [field]: val
      };
      saveSettingsToStorage(updated);
      return updated;
    });
  };

  // Automatically lock orientation to landscape on mobile when playing any video
  useEffect(() => {
    if (playingVideo && isMobileDevice()) {
      lockToLandscape(document.documentElement);
      return () => {
        unlockOrientation();
      };
    }
  }, [playingVideo]);

  // Global keybind for 'm' to play last played media when player is closed
  useEffect(() => {
    const handleGlobalKeyDown = (e: KeyboardEvent) => {
      // Avoid triggering when user is typing in inputs or textarea
      if (
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLTextAreaElement ||
        (e.target as HTMLElement).isContentEditable
      ) {
        return;
      }

      if (!playingVideo) {
        const keyLower = e.key.toLowerCase();
        if (keyLower === 's') {
          e.preventDefault();
          setActiveTab('settings');
        } else if (keyLower === 'd') {
          e.preventDefault();
          setActiveTab('history');
        } else if (keyLower === 'w') {
          e.preventDefault();
          setActiveTab('library');
        } else if (keyLower === 'a') {
          e.preventDefault();
          setActiveTab('calendar');
        } else if (keyLower === 'f') {
          e.preventDefault();
          setActiveTab('home');
          handleSelectLocalFile();
        } else if (keyLower === 'm') {
          e.preventDefault();
          // Find last played video in history
          const lastPlayed = [...videos]
            .filter(v => v.lastPlayedDate)
            .sort((a, b) => new Date(b.lastPlayedDate!).getTime() - new Date(a.lastPlayedDate!).getTime())[0];

          if (lastPlayed) {
            handlePlayVideo(lastPlayed);
          }
        }
      }
    };

    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => window.removeEventListener('keydown', handleGlobalKeyDown);
  }, [playingVideo, videos]);

  useEffect(() => {
    if (playingVideo && settings.saveHistory) {
      localStorage.setItem('valor_last_playing_id', playingVideo.id);
    }
  }, [playingVideo, settings.saveHistory]);

  const saveVideosToStorage = (videoList: VideoItem[], forceSync = false) => {
    if (saveTimeoutRef.current) {
      clearTimeout(saveTimeoutRef.current);
      saveTimeoutRef.current = null;
    }

    const performSave = async () => {
      try {
        const videosKey = settings.userId === 'local' || !settings.userId ? 'valor_videos' : `valor_videos_${settings.userId}`;
        if (loadedVideosUserIdRef.current !== settings.userId) {
          return;
        }
        if (!settings.saveHistory) {
          localStorage.removeItem(videosKey);
          localStorage.removeItem('valor_last_playing_id');
          return;
        }

        // Store all videos in the database and local storage without pruning
        // Do not copy a live byte-range capability into synced profile history.
        const targetVideos = videoList.map(v => v.id.startsWith('collection-') ? {...v, url:'valor:'+v.id} : v);

        await storageProvider.saveHistory(targetVideos, forceSync);

        // Preserve all file handles in IndexedDB across reloads, playlists, and aliases

        // Ensure subtitle tracks with cues are backed up into browser storage
        targetVideos.forEach(v => {
          if (v.subtitleTracks && v.subtitleTracks.some(t => t.cues && t.cues.length > 0)) {
            saveEmbedSubtitles(v, v.subtitleTracks);
          }
        });

        const serialized = targetVideos.map(v => ({
          id: v.id,
          title: v.title,
          url: v.type === 'url' ? v.url : '',
          type: v.type,
          fileName: v.file ? v.file.name : (v as any).fileName,
          duration: v.duration,
          format: v.format,
          streams: v.streams,
          audioTracks: (v.audioTracks || []).map(t => ({
            id: t.id,
            name: t.name,
            url: t.isExtracted ? '' : t.url,
            isExtracted: t.isExtracted,
            streamIndex: t.streamIndex,
            language: t.language,
            codec: t.codec
          })),
          subtitleTracks: (v.subtitleTracks || []).map(t => ({
            id: t.id,
            name: t.name,
            url: t.isExtracted ? '' : t.url,
            cues: [],
            isExtracted: t.isExtracted,
            streamIndex: t.streamIndex,
            language: t.language,
            format: t.format
          })),
          currentTime: v.currentTime || 0,
          lastPlayedDate: v.lastPlayedDate,
          totalTimeWatched: (v as any).totalTimeWatched,
          rating: (v as any).rating,
          timeToFinish: (v as any).timeToFinish,
          localFilePath: v.localFilePath,
          playedDates: v.playedDates,
          bookmarks: v.bookmarks || [],
          tmdbId: v.tmdbId,
          hasScrobbledTrakt: v.hasScrobbledTrakt
        }));

        try {
          localStorage.setItem(videosKey, JSON.stringify(serialized));
        } catch (err: any) {
          if (err.name === 'QuotaExceededError' || err.code === 22) {
            console.warn('LocalStorage quota exceeded. Evicting older video history...');
            let currentList = [...serialized];
            while (currentList.length > 1) {
              currentList.pop();
              try {
                localStorage.setItem(videosKey, JSON.stringify(currentList));
                break;
              } catch (retryErr) {
                // keep popping
              }
            }
          } else {
            console.error('Failed to save videos to localStorage:', err);
          }
        }
      } catch (err) {
        console.error('Failed to serialize videos for localStorage:', err);
      }
    };

    if (forceSync) {
      performSave();
    } else {
      saveTimeoutRef.current = setTimeout(performSave, 500);
    }
  };

  useEffect(() => {
    saveVideosToStorage(videos, false);
  }, [videos]);

  useEffect(() => {
    // Check if the playingVideo is unplayable (dead local blob URL with no File object)
    const isFileObj = (obj: any): obj is File => obj instanceof File || (obj && typeof obj.size === 'number' && typeof obj.slice === 'function');
    const isPlayable = playingVideo && (
      playingVideo.type !== 'local' || 
      playingVideo.localFilePath || 
      isFileObj(playingVideo.file) || 
      (playingVideo as any).hasHandle || 
      (playingVideo.url && !playingVideo.url.startsWith('blob:'))
    );

    if (playingVideo && !isPlaybackRestoring && !isPlayable) {
      const triggerReassociate = async () => {
        pendingLocalReassociateIdRef.current = playingVideo.id;
        
        // Try restoring from IndexedDB handle (silently if permission is already granted)
        try {
          const handle = await getFileHandle(playingVideo.id);
          if (handle) {
            const options = { mode: 'read' as const };
            if ((await (handle as any).queryPermission(options)) === 'granted') {
              const file = await handle.getFile();
              await processLocalVideo(file, playingVideo.id, handle);
              return;
            } else {
              // Permission is 'prompt'. Can't auto-request without user gesture.
              // The player will mount with the lock overlay for user-initiated permission.
              return;
            }
          }
        } catch (err) {
          console.error('[Recovery] Failed during startup IndexedDB handle check:', err);
        }

        // No handle found — the player will mount with the lock overlay.
        // User can click "Resume Playback" to trigger onReassociate (which falls back to file picker).
      };
      triggerReassociate();
    }
  }, [playingVideo, isPlaybackRestoring]);

  useEffect(() => {
    // Sync the loaded history user ID reference when the videos list changes
    loadedVideosUserIdRef.current = settings.userId;
  }, [videos]);

  const handleUpdateVideo = (updatedVideoOrUpdater: VideoItem | ((prev: VideoItem) => VideoItem), isExiting = false, targetVideoId?: string, forceSave = false) => {
    setVideos((prev) => {
      let targetVideo: VideoItem | null = null;
      if (typeof updatedVideoOrUpdater !== 'function') {
        targetVideo = updatedVideoOrUpdater;
      } else {
        const activePlaying = targetVideoId ? { id: targetVideoId } : playingVideo;
        if (activePlaying) {
          const current = prev.find(v => v.id === activePlaying.id);
          if (current) {
            targetVideo = (updatedVideoOrUpdater as Function)(current);
          }
        }
      }

      if (targetVideo && targetVideo.subtitleTracks && targetVideo.subtitleTracks.some(t => t.cues && t.cues.length > 0)) {
        saveEmbedSubtitles(targetVideo, targetVideo.subtitleTracks);
      }

      if (targetVideo && typeof targetVideo.currentTime === 'number' && targetVideo.currentTime > 0) {
        updatePlaylistSavedTime(targetVideo.id, targetVideo.currentTime, parseDurationToSeconds(targetVideo.duration));
      }

      let nextVideos: VideoItem[];
      if (!targetVideo) {
        nextVideos = prev.map((v) => {
          const isTarget = typeof updatedVideoOrUpdater === 'function'
            ? ((targetVideoId ? v.id === targetVideoId : playingVideo && v.id === playingVideo.id))
            : v.id === updatedVideoOrUpdater.id;
          if (isTarget) {
            const updatedItem = typeof updatedVideoOrUpdater === 'function' ? (updatedVideoOrUpdater as Function)(v) : updatedVideoOrUpdater;
            return {
              ...updatedItem,
              lastPlayedDate: new Date().toISOString()
            };
          }
          return v;
        });
      } else {
        const seriesInfo = targetVideo.title ? classifyVideoTitle(targetVideo.title) : null;
        const isSeries = seriesInfo && seriesInfo.type === 'series';
        const seriesTitle = isSeries ? seriesInfo.seriesTitle : undefined;
        const targetBookmarks = targetVideo.bookmarks || [];

        nextVideos = prev.map((v) => {
          const isTarget = v.id === targetVideo!.id;
          if (isTarget) {
            return {
              ...targetVideo!,
              lastPlayedDate: new Date().toISOString()
            };
          }

          if (seriesTitle && v.title) {
            const otherSeriesInfo = classifyVideoTitle(v.title);
            if (otherSeriesInfo.type === 'series' && otherSeriesInfo.seriesTitle === seriesTitle) {
              const otherBookmarks = v.bookmarks || [];
              let updatedOtherBookmarks = [...otherBookmarks];

              if (targetBookmarks.length > 0) {
                targetBookmarks.forEach((tb) => {
                  const isIntro = tb.isIntro || tb.category === 'Intro';
                  const isOutro = tb.isOutro || tb.category === 'Outro';
                  
                  if (isIntro) {
                    updatedOtherBookmarks = updatedOtherBookmarks.filter((b) => !b.isIntro && b.category !== 'Intro');
                  } else if (isOutro) {
                    updatedOtherBookmarks = updatedOtherBookmarks.filter((b) => !b.isOutro && b.category !== 'Outro');
                  } else if (tb.label) {
                    updatedOtherBookmarks = updatedOtherBookmarks.filter((b) => b.label !== tb.label);
                  }

                  updatedOtherBookmarks.push({
                    ...tb,
                    id: `bm-${tb.isIntro ? 'intro' : tb.isOutro ? 'outro' : tb.id || Date.now()}-${v.id}`
                  });
                });
              }

              return {
                ...v,
                bookmarks: updatedOtherBookmarks.sort((a, b) => a.time - b.time)
              };
            }
          }

          return v;
        });
      }

      saveVideosToStorage(nextVideos, isExiting || forceSave);
      return nextVideos;
    });
    if (!isExiting) {
      setPlayingVideo((prevPlaying) => {
        if (prevPlaying) {
          const isTarget = typeof updatedVideoOrUpdater === 'function'
            ? true
            : prevPlaying.id === updatedVideoOrUpdater.id;
          if (isTarget) {
            return typeof updatedVideoOrUpdater === 'function' ? (updatedVideoOrUpdater as Function)(prevPlaying) : updatedVideoOrUpdater;
          }
        }
        return prevPlaying;
      });
    }
  };

  // Local File Drag & Drop handlers
  const handleDrag = (e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (e.type === 'dragenter' || e.type === 'dragover') {
      setIsDragActive(true);
    } else if (e.type === 'dragleave') {
      setIsDragActive(false);
    }
  };

  /** Build a PlaylistItem from a File + optional FileSystemFileHandle */
  const buildPlaylistItem = async (file: File, handle?: FileSystemFileHandle): Promise<PlaylistItem> => {
    const fp = makeFingerprint(file);
    const title = file.name.replace(/\.[^/.]+$/, '');
    // Retrieve saved time from mediaTimestampStorage
    const savedEntry = getMediaTimestamp({ id: fp, fileName: file.name, title } as any);
    return {
      id: fp,
      fingerprint: fp,
      name: file.name,
      title,
      fileName: file.name,
      size: file.size,
      lastModified: file.lastModified,
      savedTime: savedEntry > 0 ? savedEntry : undefined,
      file,
      handle,
    };
  };

  /**
   * Flatten a DataTransferItemList into (File, FileSystemFileHandle | undefined)[] pairs.
   * Uses getAsFileSystemHandle() where available so handles are persistent.
   */
  const extractDropItems = async (transfer: DataTransfer): Promise<{ file: File; handle?: FileSystemFileHandle }[]> => {
    const result: { file: File; handle?: FileSystemFileHandle }[] = [];
    const items = Array.from(transfer.items ?? []);
    for (const item of items) {
      if (item.kind !== 'file') continue;
      try {
        if ('getAsFileSystemHandle' in item) {
          const h = await (item as any).getAsFileSystemHandle();
          if (!h) continue;
          if (h.kind === 'directory') {
            // Recursively collect video files from directory
            for await (const [, entry] of (h as any).entries()) {
              if (entry.kind === 'file') {
                try {
                  const f: File = await (entry as FileSystemFileHandle).getFile();
                  if (/\.(mp4|mkv|webm|mov|avi|m4v|ts|ogv)$/i.test(f.name)) {
                    result.push({ file: f, handle: entry as FileSystemFileHandle });
                  }
                } catch {}
              }
            }
          } else if (h.kind === 'file') {
            const f: File = await (h as FileSystemFileHandle).getFile();
            if (/\.(mp4|mkv|webm|mov|avi|m4v|ts|ogv)$/i.test(f.name)) {
              result.push({ file: f, handle: h as FileSystemFileHandle });
            }
          }
          continue;
        }
      } catch {}
      // Fallback
      const f = item.getAsFile();
      if (f && /\.(mp4|mkv|webm|mov|avi|m4v|ts|ogv)$/i.test(f.name)) {
        result.push({ file: f });
      }
    }
    // Also handle legacy files list if items was empty
    if (result.length === 0 && transfer.files.length > 0) {
      for (const f of Array.from(transfer.files)) {
        if (/\.(mp4|mkv|webm|mov|avi|m4v|ts|ogv)$/i.test(f.name)) {
          result.push({ file: f });
        }
      }
    }
    return result;
  };

  const handleDrop = async (e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    setIsDragActive(false);
    if (e.dataTransfer.files.length===1 && /\.torrent$/i.test(e.dataTransfer.files[0].name)) return collections.file(e.dataTransfer.files[0]);

    // If a single directory handle was dropped, load as folder playlist
    if (e.dataTransfer.items && e.dataTransfer.items.length === 1 && 'getAsFileSystemHandle' in e.dataTransfer.items[0]) {
      try {
        const h = await (e.dataTransfer.items[0] as any).getAsFileSystemHandle();
        if (h && h.kind === 'directory') {
          const folderItems = await loadFolderPlaylist(h, h.name);
          if (folderItems.length > 0 && !playingVideo) {
            await playIndex(0);
          }
          return;
        }
      } catch {}
    }

    const dropped = await extractDropItems(e.dataTransfer);
    if (dropped.length === 0) return;

    // Store handles in IndexedDB
    for (const { file, handle } of dropped) {
      if (handle) {
        const fp = makeFingerprint(file);
        await storeFileHandle(fp, handle).catch(() => {});
      }
    }

    // Build playlist items (natural-sorted, de-duplicated happens inside addPlaylistItems)
    const newItems = await Promise.all(dropped.map(({ file, handle }) => buildPlaylistItem(file, handle)));

    if (dropped.length === 1 && !playingVideo) {
      // Single file, nothing playing → play immediately as standalone file without playlist
      clearPlaylist();
      await processLocalVideo(dropped[0].file, makeFingerprint(dropped[0].file), dropped[0].handle);
      return;
    }

    if (playingVideo && dropped.length === 1) {
      // Single file dropped while playing → offer choice
      setPendingDropFiles({
        items: newItems,
        onPlayNow: async () => {
          setPendingDropFiles(null);
          clearPlaylist();
          await processLocalVideo(dropped[0].file, makeFingerprint(dropped[0].file), dropped[0].handle);
        },
        onAddToQueue: () => {
          setPendingDropFiles(null);
          addPlaylistItems(newItems, false);
        },
      });
      return;
    }

    // Multiple files → add to playlist and start first if nothing playing
    addPlaylistItems(newItems, false);
    if (!playingVideo && newItems.length > 0) {
      const first = newItems[0];
      await processLocalVideo(first.file!, makeFingerprint(first.file!), first.handle);
    }
  };

  const handleFileSelect = async (e: React.ChangeEvent<HTMLInputElement>) => {
    if (e.target.files && e.target.files.length > 0) {
      if (e.target.files.length===1 && /\.torrent$/i.test(e.target.files[0].name)) {
        collections.file(e.target.files[0]); e.target.value=''; return;
      }
      if (e.target.files.length === 1) {
        const file = e.target.files[0];
        const fp = makeFingerprint(file);
        clearPlaylist();
        await processLocalVideo(file, fp);
      } else {
        const files = Array.from(e.target.files);
        const items = await Promise.all(files.map(f => buildPlaylistItem(f)));
        addPlaylistItems(items, false);
        const sorted = naturalSortItems(items);
        const first = sorted[0];
        await processLocalVideo(first.file!, makeFingerprint(first.file!));
      }
    }
  };

  const handleHistoryVideoSelect = async (e: React.ChangeEvent<HTMLInputElement>) => {
    isPickerOpenRef.current = false;
    if (e.target.files && e.target.files[0]) {
      const file = e.target.files[0];
      const targetId = pendingLocalReassociateIdRef.current;
      if (!targetId) return;
      pendingLocalReassociateIdRef.current = null;
      await processLocalVideo(file, targetId);
    }
  };

  // Select local file(s) — showOpenFilePicker({ multiple: true }) or fallback input
  const handleSelectLocalFile = async () => {
    isPickerOpenRef.current = false;

    // Unlock Web Audio context while user gesture is active from the click
    try {
      const AudioCtx = window.AudioContext || (window as any).webkitAudioContext;
      if (AudioCtx) {
        const dummyCtx = new AudioCtx();
        dummyCtx.resume().then(() => dummyCtx.close()).catch(() => {});
      }
    } catch {}

    const openWithInput = () => {
      const input = document.createElement('input');
      input.type = 'file';
      input.multiple = true;
      input.accept = 'video/*,.mp4,.mkv,.webm,.mov,.avi,.m4v';
      input.style.display = 'none';
      document.body.appendChild(input);
      input.onchange = async () => {
        if (input.files && input.files.length > 0) {
          const files = Array.from(input.files);
          if (files.length === 1) {
            const file = files[0];
            const fp = makeFingerprint(file);
            clearPlaylist();
            await processLocalVideo(file, fp);
          } else {
            const items: PlaylistItem[] = [];
            for (const f of files) {
              items.push(await buildPlaylistItem(f));
            }
            addPlaylistItems(items, false);
            const sorted = naturalSortItems(items);
            const first = sorted[0];
            await processLocalVideo(first.file!, makeFingerprint(first.file!));
          }
        }
        input.remove();
      };
      input.click();
    };

    // Chromium strictly blocks showOpenFilePicker in fullscreen; use input fallback
    if (typeof document !== 'undefined' && document.fullscreenElement) {
      openWithInput();
      return;
    }

    try {
      if ('showOpenFilePicker' in window) {
        isPickerOpenRef.current = true;
        let handles: FileSystemFileHandle[] = [];
        try {
          handles = await (window as any).showOpenFilePicker({
            multiple: true,
            types: [{
              description: 'Video Files',
              accept: {
                'video/mp4': ['.mp4', '.m4v'],
                'video/webm': ['.webm'],
                'video/x-matroska': ['.mkv'],
                'video/quicktime': ['.mov'],
                'video/x-msvideo': ['.avi']
              }
            }]
          });
        } catch (pickerErr: any) {
          if (pickerErr?.name === 'AbortError') {
            return;
          }
          console.warn('showOpenFilePicker failed, falling back to input:', pickerErr);
          openWithInput();
          return;
        }

        if (handles.length === 1) {
          const handle = handles[0];
          const file = await handle.getFile();
          const fingerprint = makeFingerprint(file);
          await storeFileHandle(fingerprint, handle).catch(() => {});
          await storeFileHandle(`local-${fingerprint}`, handle).catch(() => {});
          clearPlaylist();
          await processLocalVideo(file, fingerprint, handle);
        } else if (handles.length > 1) {
          // Build items and store handles
          const items: PlaylistItem[] = [];
          for (const handle of handles) {
            const file = await handle.getFile();
            const fp = makeFingerprint(file);
            await storeFileHandle(fp, handle).catch(() => {});
            await storeFileHandle(`local-${fp}`, handle).catch(() => {});
            items.push(await buildPlaylistItem(file, handle));
          }
          addPlaylistItems(items, false);
          // Start playing the first one (natural-sorted order)
          const sorted = naturalSortItems(items);
          const first = sorted[0];
          await processLocalVideo(first.file!, makeFingerprint(first.file!), first.handle);
        }
      } else {
        openWithInput();
      }
    } catch (err) {
      console.error('File picker cancelled or failed:', err);
    } finally {
      isPickerOpenRef.current = false;
    }
  };

  /** Open a directory picker and add all video files from it. */
  const handleSelectDirectory = async () => {
    if (!('showDirectoryPicker' in window)) return;
    try {
      const dirHandle = await (window as any).showDirectoryPicker({ mode: 'read' });
      const folderItems = await loadFolderPlaylist(dirHandle, dirHandle.name);
      if (folderItems.length > 0 && !playingVideo) {
        await playIndex(0);
      }
    } catch (err: any) {
      if (err.name !== 'AbortError') {
        console.error('Directory picker failed:', err);
      }
    }
  };

  /** Fast-probe MKV / MP4 container headers directly from File for instant track & duration readiness */
  const fastProbeMediaFile = async (file: File): Promise<{
    duration?: string;
    format?: string;
    streams?: any[];
    seekMap?: any[];
    timecodeScale?: number;
  }> => {
    try {
      const fileSource = new FileByteSource(file);
      const lowerName = file.name.toLowerCase();
      if (lowerName.endsWith('.mkv') || lowerName.endsWith('.webm')) {
        const mkvInfo = await parseMkv(fileSource);
        if (mkvInfo && mkvInfo.tracks && mkvInfo.tracks.length > 0) {
          return {
            format: lowerName.endsWith('.webm') ? 'webm' : 'matroska',
            duration: mkvInfo.duration > 0 ? String(mkvInfo.duration) : undefined,
            seekMap: mkvInfo.seekMap && mkvInfo.seekMap.length > 0 ? mkvInfo.seekMap : undefined,
            timecodeScale: mkvInfo.timecodeScale,
            streams: mkvInfo.tracks.map((t, idx) => ({
              index: t.number > 0 ? t.number - 1 : idx,
              type: t.type,
              codec: normalizeMkvCodec(t.codec),
              language: t.language || 'und',
              title: t.title || ''
            }))
          };
        }
      } else if (lowerName.endsWith('.mp4') || lowerName.endsWith('.m4v') || lowerName.endsWith('.mov')) {
        const mp4Info = await parseMp4(fileSource);
        if (mp4Info && mp4Info.tracks && mp4Info.tracks.length > 0) {
          return {
            format: 'mp4',
            duration: mp4Info.duration > 0 ? String(mp4Info.duration) : undefined,
            seekMap: mp4Info.tracks[0]?.seekMap?.timeToOffset,
            streams: mp4Info.tracks.map((t: any, idx: number) => ({
              index: idx,
              type: t.type,
              codec: t.codec || '',
              language: t.language || 'und',
              title: t.title || ''
            }))
          };
        }
      }
    } catch (err) {
      console.warn('[fastProbeMediaFile] Container fast-parse fallback to autoProbe:', err);
    }
    return {};
  };

  // Import a local video file with deduplication, merging, and handle storage
  const processLocalVideo = async (file: File, customId?: string, fileHandle?: FileSystemFileHandle) => {
    isPickerOpenRef.current = false;
    const blobUrl = URL.createObjectURL(file);
    const title = file.name.replace(/\.[^/.]+$/, '');
    const fingerprint = `local-${file.name}_${file.size}_${file.lastModified}`;
    const targetId = fingerprint;

    let finalCustomId = customId;
    if (customId) {
      const targetHistVideo = videos.find(v => v.id === customId);
      if (targetHistVideo) {
        const histName = (targetHistVideo.fileName || '').toLowerCase();
        const histTitle = (targetHistVideo.title || '').toLowerCase();
        const currentName = file.name.toLowerCase();
        const currentTitle = title.toLowerCase();
        const matchesName = histName === currentName || histTitle === currentTitle;
        if (!matchesName) {
          // File name mismatch! Check if there's a matching history entry for the selected file name/title
          const betterMatch = videos.find(v => 
            v.type === 'local' && (
              (v.fileName && v.fileName.toLowerCase() === currentName) ||
              (v.title && v.title.toLowerCase() === currentTitle)
            )
          );
          if (betterMatch) {
            finalCustomId = betterMatch.id;
          } else {
            finalCustomId = undefined;
          }
        }
      }
    } else {
      // No customId provided (e.g. they dropped a file or used open-file directly),
      // we check if there's a historical entry for this file name/title to resume it!
      const betterMatch = videos.find(v => 
        v.type === 'local' && (
          (v.fileName && v.fileName.toLowerCase() === file.name.toLowerCase()) ||
          (v.title && v.title.toLowerCase() === title.toLowerCase())
        )
      );
      if (betterMatch) {
        finalCustomId = betterMatch.id;
      }
    }

    let maxCurrentTime = 0;
    // Check persistent site storage for exact saved timestamp position
    const persistentTimestamp = getMediaTimestamp({
      id: targetId,
      fileName: file.name,
      title: title,
      localFilePath: (file as any).path || (file as any).localFilePath || undefined
    });
    if (persistentTimestamp > 0) {
      maxCurrentTime = persistentTimestamp;
    }

    // Check if this item exists in playlist items with saved progress
    const matchedPlaylistItem = playlist.items.find(it =>
      (it.id && (it.id === targetId || it.id === customId || it.id === finalCustomId)) ||
      (it.fingerprint && (it.fingerprint === targetId || it.fingerprint === customId || it.fingerprint === finalCustomId)) ||
      (it.fileName && it.fileName.toLowerCase() === file.name.toLowerCase()) ||
      (it.title && it.title.toLowerCase() === title.toLowerCase())
    );
    if (matchedPlaylistItem && typeof matchedPlaylistItem.savedTime === 'number' && matchedPlaylistItem.savedTime > maxCurrentTime) {
      maxCurrentTime = matchedPlaylistItem.savedTime;
    }

    const mergedAudioTracks: CustomAudioTrack[] = [];
    const mergedSubtitleTracks: CustomSubtitleTrack[] = [];
    let mergedDuration: string | undefined = undefined;
    let mergedFormat: string | undefined = undefined;
    let mergedStreams: any[] | undefined = undefined;

    // Find all matching items in history (legacy or fingerprint style) using current state
    const matches = videos.filter(v => 
      v.id === targetId || 
      (finalCustomId && v.id === finalCustomId) ||
      (v.type === 'local' && (
        (v.fileName && v.fileName.toLowerCase() === file.name.toLowerCase()) ||
        (v.title && v.title.toLowerCase() === title.toLowerCase()) ||
        v.id === targetId
      ))
    );

    // Extract and merge metadata from matches
    matches.forEach(m => {
      if (m.currentTime && m.currentTime > maxCurrentTime) {
        maxCurrentTime = m.currentTime;
      }
      if (m.duration && !mergedDuration) {
        mergedDuration = m.duration;
      }
      if (m.format && !mergedFormat) {
        mergedFormat = m.format;
      }
      if (m.streams && !mergedStreams) {
        mergedStreams = m.streams;
      }
      
      // Merge audio tracks
      if (m.audioTracks) {
        m.audioTracks.forEach(t => {
          if (!mergedAudioTracks.some(existingT => existingT.id === t.id || existingT.name === t.name)) {
            mergedAudioTracks.push(t);
          }
        });
      }

      // Merge subtitle tracks
      if (m.subtitleTracks) {
        m.subtitleTracks.forEach(t => {
          if (!mergedSubtitleTracks.some(existingT => existingT.id === t.id || existingT.name === t.name)) {
            mergedSubtitleTracks.push(t);
          }
        });
      }

      // Clean up old File handles in IndexedDB asynchronously
      if (m.id !== targetId) {
        (async () => {
          try {
            const oldHandle = await getFileHandle(m.id);
            if (oldHandle) {
              await storeFileHandle(targetId, oldHandle);
            }
            await removeFileHandle(m.id);
          } catch (err) {
            console.error(`Failed to migrate file handle from ${m.id} to ${targetId}:`, err);
          }
        })();
      }
    });

    let mergedSeekMap: any[] | undefined = undefined;
    let mergedTimecodeScale: number | undefined = undefined;

    // Fast container pre-probe for local files so PlaybackController and audio tracks
    // are immediately available on first selection without needing a reload!
    if (!mergedStreams && file) {
      const probed = await fastProbeMediaFile(file);
      if (probed.format) mergedFormat = probed.format;
      if (probed.duration && !mergedDuration) mergedDuration = probed.duration;
      if (probed.seekMap) mergedSeekMap = probed.seekMap;
      if (probed.timecodeScale) mergedTimecodeScale = probed.timecodeScale;
      if (probed.streams) mergedStreams = probed.streams;
    }

    if (mergedAudioTracks.length === 0 && mergedStreams) {
      mergedStreams
        .filter((s: any) => s.type === 'audio')
        .forEach((s: any) => {
          mergedAudioTracks.push({
            id: String(s.index),
            streamIndex: s.index,
            name: s.title || (s.language && s.language !== 'und' ? `Audio (${s.language.toUpperCase()})` : `Audio Track ${s.index + 1}`),
            language: s.language || 'und',
            codec: s.codec,
            url: '',
            isExtracted: false
          });
        });
    }

    if (mergedSubtitleTracks.length === 0 && mergedStreams) {
      mergedStreams
        .filter((s: any) => s.type === 'subtitle')
        .forEach((s: any) => {
          const rawFormat = (s.codec || '').toLowerCase();
          const format = rawFormat.includes('ass') || rawFormat.includes('ssa') ? 'ass' : (rawFormat.includes('srt') || rawFormat.includes('subrip') ? 'srt' : 'vtt');
          mergedSubtitleTracks.push({
            id: String(s.index),
            streamIndex: s.index,
            name: s.title || (s.language && s.language !== 'und' ? `Subtitle (${s.language.toUpperCase()})` : `Subtitle Track ${s.index + 1}`),
            language: s.language || 'und',
            format,
            cues: [],
            url: '',
            isExtracted: false
          });
        });
    }

    const newVideoItem: VideoItem = {
      id: targetId,
      title,
      url: blobUrl,
      type: 'local',
      sourceType: 'local',
      isRemote: false,
      file: file,
      fileName: file.name,
      currentTime: maxCurrentTime,
      resumeTime: maxCurrentTime,
      duration: mergedDuration,
      format: mergedFormat,
      streams: mergedStreams,
      seekMap: mergedSeekMap,
      timecodeScale: mergedTimecodeScale,
      audioTracks: mergedAudioTracks,
      subtitleTracks: mergedSubtitleTracks,
      lastPlayedDate: new Date().toISOString(),
      localFilePath: (file as any).path || (file as any).localFilePath || undefined
    };

    setVideos(prev => {
      const newIdentity = getVideoIdentity(newVideoItem);
      const filtered = prev.filter(v => v.id !== targetId && getVideoIdentity(v) !== newIdentity && !matches.some(m => m.id === v.id));
      return mergeOrAddVideo(filtered, newVideoItem);
    });

    setPlayingVideo(newVideoItem);

    // Make sure the file handle is stored in IndexedDB if provided
    if (fileHandle) {
      try {
        await storeFileHandle(targetId, fileHandle);
      } catch (err) {
        console.error('Failed to store handle in IndexedDB:', err);
      }
    }
  };

  /**
   * playIndex — the central playlist switching function.
   *
   * Dispose order (see explanation at top of file):
   *   1. Bump the switch token so stale async loads bail out early.
   *   2. Persist outgoing timestamp and watch-history.
   *   3. End the Trakt scrobble (fires synchronously via beforeunload-style flush).
   *   4. Revoke the old blob URL (after the caller's player unmount disposes the
   *      PlaybackController — the React key change on LocalVideoPlayer handles
   *      controller.destroy() + audioScheduler.stopAll() + FFmpeg cleanup).
   *   5. Resolve the new item's File (from memory, IndexedDB handle, or show-permission prompt).
   *   6. Load via processLocalVideo.
   *
   * The token check at step 5/6 prevents a slow handle resolution from overwriting a
   * newer switch that happened while this one was still pending.
   */
  const playIndex = async (targetIdx: number, preferredAudioLang?: string, preferredSubLang?: string) => {
    const myToken = ++switchTokenRef.current;
    const items = playlist.items;
    if (targetIdx < 0 || targetIdx >= items.length) return;

    const item = items[targetIdx];
    setPlaylistIndex(targetIdx);

    // If the item has an error state, do not cascade-skip the queue
    if (item.error) {
      addToast(`"${item.title || item.name}" – file missing or inaccessible. Click "Locate file" in playlist to re-link.`, 'error');
      setShowPlaylistPanel(true);
      return;
    }

    // Step 1 - 5 in exact required dispose order:
    // 1) Persist outgoing timestamp and watch history
    // 2) End Trakt scrobble
    // 3) Fully dispose PlaybackController and cancel scheduled AudioBufferSourceNodes and in-flight FFmpeg decode jobs
    // 4) Reset BufferScheduler & video element
    // 5) Revoke old blob URL
    await disposeActiveLocalPlayer();
    if (switchTokenRef.current !== myToken) return;

    // ── Resolve File ────────────────────────────────────────────────────────
    let resolvedFile: File | null = item.file ?? null;
    let resolvedHandle: FileSystemFileHandle | undefined = item.handle;

    if (!resolvedFile) {
      try {
        resolvedFile = await resolveItemFile(item);
        resolvedHandle = item.handle;
      } catch (err) {
        console.warn(`[playIndex] resolveItemFile failed for ${item.title}:`, err);
      }

      if (!resolvedFile) {
        const candidateKeys = [
          item.id,
          item.fingerprint,
          item.id ? item.id.replace(/^local-/, '') : '',
          item.fingerprint ? `local-${item.fingerprint}` : '',
          item.name,
          item.title,
          item.fileName
        ].filter(Boolean) as string[];

        for (const k of candidateKeys) {
          try {
            const h = await getFileHandle(k);
            if (h) {
              const perm = await verifyPermission(h);
              if (perm) {
                resolvedFile = await h.getFile();
                resolvedHandle = h;
                break;
              }
            }
          } catch {}
        }
      }
    }

    if (switchTokenRef.current !== myToken) return; // Stale load

    if (!resolvedFile) {
      // Missing or moved file: mark ONLY this item with Locate file; never cascade-skip or empty the list
      markPlaylistError(item.id || item.fingerprint);
      addToast(`"${item.title || item.name}" – file not accessible. Click "Locate file" in playlist to re-link.`, 'error');
      setShowPlaylistPanel(true);
      return;
    }

    if (switchTokenRef.current !== myToken) return;

    // Step 6: Load the new item via processLocalVideo
    await processLocalVideo(resolvedFile, item.id || item.fingerprint, resolvedHandle);

    // Update playlist item with live handle/file for future switches
    setPlaylist(prev => ({
      ...prev,
      items: prev.items.map(it =>
        (it.id || it.fingerprint) === (item.id || item.fingerprint)
          ? { ...it, file: resolvedFile!, handle: resolvedHandle, error: false }
          : it
      ),
    }));
  };

  /** Finish playback session and return to home page */
  const isFinishingSessionRef = useRef(false);

  const handleFinishSession = useCallback(async () => {
    if (isFinishingSessionRef.current) return;
    isFinishingSessionRef.current = true;
    const myToken = ++switchTokenRef.current;

    const currentVideo = playingVideo;
    if (!currentVideo) {
      isFinishingSessionRef.current = false;
      return;
    }

    // 1. Mark item completed in mediaTimestampStorage (reset resume timestamp to 0 so reopening starts at 0)
    saveMediaTimestamp(currentVideo, 0, Number(currentVideo.duration) || 0, currentVideo.title, true);

    // 2. Complete Trakt scrobble
    const traktToken = settings.traktAccessToken;
    if (traktToken) {
      try {
        syncTraktHistory(currentVideo, traktToken).catch(() => {});
      } catch {}
    }

    // 3. Mark completed and update history at top of videos list
    setVideos(prev => {
      const existing = prev.find(v => v.id === currentVideo.id || (v.fileName && v.fileName === currentVideo.fileName));
      const updatedItem: VideoItem = {
        ...(existing || currentVideo),
        currentTime: 0,
        isWatched: true,
        lastPlayedDate: new Date().toISOString(),
        lastPlayedAt: Date.now(),
      };
      const remaining = prev.filter(v => v.id !== currentVideo.id && (!v.fileName || v.fileName !== currentVideo.fileName));
      return [updatedItem, ...remaining];
    });

    // 4. Reset playlist's currentIndex to 0 while keeping per-item watched flags
    setPlaylist(prev => ({
      ...prev,
      currentIndex: 0,
      items: prev.items.map(it => {
        if ((it.id || it.fingerprint) === currentVideo.id) {
          return { ...it, isWatched: true, savedTime: 0 };
        }
        return it;
      }),
      updatedAt: Date.now(),
    }));

    // 5. Dispose PlaybackController, AudioBufferSourceNodes, FFmpeg decode jobs, and BufferScheduler
    await disposeActiveLocalPlayer();

    // 6. Token guard check
    if (switchTokenRef.current !== myToken) {
      isFinishingSessionRef.current = false;
      return;
    }

    // 7. Revoke blob URL
    if (currentVideo.url && currentVideo.url.startsWith('blob:')) {
      try {
        URL.revokeObjectURL(currentVideo.url);
      } catch {}
    }

    // 8. Return to home page
    setPlayingVideo(null);
    setActiveTab('home');
    isFinishingSessionRef.current = false;
  }, [playingVideo, setPlaylist, setVideos]);

  /** Open network stream prompt */
  const handleOpenNetworkStream = useCallback((inputUrl?: string) => {
    const raw = typeof inputUrl === 'string' ? inputUrl : window.prompt('Enter media stream or video URL (HLS / MP4 / etc.):');
    if (raw && raw.trim()) {
      const url = raw.trim();
      const input = classify(url);
      if (input) { setPlayingVideo(null); return collections.open(input, () => void processRemoteUrl(url,false,undefined,true)); }
      const videoItem: VideoItem = {
        id: `url-${Date.now()}-${Math.random().toString(36).substring(2, 7)}`,
        title: url.split('/').pop()?.split('?')[0] || 'Network Stream',
        url,
        type: 'url',
        sourceType: 'remote',
        isRemote: true,
        audioTracks: [],
        subtitleTracks: []
      };
      handlePlayVideo(videoItem);
    }
  }, []);

  /** Add file(s) to playlist via picker */
  const handleAddToPlaylist = useCallback(async () => {
    if ('showOpenFilePicker' in window) {
      try {
        const handles: FileSystemFileHandle[] = await (window as any).showOpenFilePicker({
          multiple: true,
          types: [{
            description: 'Video Files',
            accept: {
              'video/*': ['.mp4', '.mkv', '.webm', '.mov', '.avi', '.m4v', '.ts', '.ogv']
            }
          }]
        });
        const items: PlaylistItem[] = [];
        for (const h of handles) {
          const f = await h.getFile();
          const fp = makeFingerprint(f);
          await storeFileHandle(fp, h).catch(() => {});
          items.push(await buildPlaylistItem(f, h));
        }
        if (items.length > 0) {
          addPlaylistItems(items, true);
          addToast(`Added ${items.length} item${items.length > 1 ? 's' : ''} to playlist`, 'success');
          setShowPlaylistPanel(true);
        }
      } catch (err: any) {
        if (err.name !== 'AbortError') console.error(err);
      }
    } else {
      const input = document.createElement('input');
      input.type = 'file';
      input.multiple = true;
      input.accept = 'video/*';
      input.onchange = async () => {
        if (input.files) {
          const files = Array.from(input.files);
          const items = await Promise.all(files.map(f => buildPlaylistItem(f)));
          addPlaylistItems(items, true);
          addToast(`Added ${items.length} items to playlist`, 'success');
          setShowPlaylistPanel(true);
        }
      };
      input.click();
    }
  }, [addPlaylistItems, addToast]);

  /** Locate missing / moved file */
  const handleLocateFile = async (itemId: string) => {
    const item = playlist.items.find(it => (it.id || it.fingerprint) === itemId);
    if (!item) return;

    if ('showOpenFilePicker' in window) {
      try {
        const handles: FileSystemFileHandle[] = await (window as any).showOpenFilePicker({
          multiple: false,
          types: [{
            description: 'Video Files',
            accept: {
              'video/*': ['.mp4', '.mkv', '.webm', '.mov', '.avi', '.m4v', '.ts', '.ogv']
            }
          }]
        });
        if (handles.length > 0) {
          const handle = handles[0];
          const file = await handle.getFile();

          // Match by name, size, lastModified
          const nameMatch = file.name.toLowerCase() === (item.name || item.fileName || '').toLowerCase();
          const sizeMatch = file.size === item.size;

          if (!nameMatch && !sizeMatch) {
            const proceed = window.confirm(
              `The selected file "${file.name}" does not match the original "${item.name || item.title}". Do you want to use it anyway?`
            );
            if (!proceed) return;
          }

          await locateFile(itemId, file, handle);
          await storeFileHandle(itemId, handle);
          markPlaylistError(itemId, false);
          addToast(`Located "${file.name}" successfully!`, 'success');
        }
      } catch (err: any) {
        if (err.name !== 'AbortError') {
          console.error('Error locating file:', err);
        }
      }
    } else {
      const input = document.createElement('input');
      input.type = 'file';
      input.accept = 'video/*';
      input.onchange = async () => {
        const file = input.files?.[0];
        if (file) {
          await locateFile(itemId, file);
          markPlaylistError(itemId, false);
          addToast(`Updated "${file.name}"`, 'success');
        }
      };
      input.click();
    }
  };

  /** Prefetch next item's container metadata in the last 60 seconds without decoding */
  const handlePlaylistPrefetchNext = useCallback(async () => {
    const curIdx = playlist.items.findIndex(it => (it.id || it.fingerprint) === playingVideo?.id);
    if (curIdx < 0) return;
    const nextIdx = playlistNextIndex(curIdx);
    if (nextIdx < 0 || nextIdx >= playlist.items.length) return;
    const nextItem = playlist.items[nextIdx];
    try {
      const file = await resolveItemFile(nextItem);
      if (file) {
        // Read first 64KB slice into memory to warm cache and file handle without decoding
        await file.slice(0, 64 * 1024).arrayBuffer();
      }
    } catch (err) {
      console.warn('[Playlist] Metadata prefetch error:', err);
    }
  }, [playlist, playingVideo?.id, playlistNextIndex, resolveItemFile]);

  // ── Restore playlist on launch ──────────────────────────────────────────
  useEffect(() => {
    if (restoreAttemptedRef.current) return;
    if (!playlist || !playlist.items || playlist.items.length === 0) return;

    restoreAttemptedRef.current = true;
    console.log(`[App Startup] Playlist "${playlist.name}" loaded with ${playlist.items.length} items rendered purely from stored metadata.`);
  }, [playlist.items.length, playlist.name]);

  const handlePlayVideo = async (video: VideoItem) => {
    if (video.id.startsWith('collection-')) return collections.restore(video);
    if (video.type === 'url' && video.url && !video.localFilePath) {
      const input = classify(video.url);
      if (input && !input.sniff) return collections.open(input);
    }
    isPickerOpenRef.current = false;

    // Deactivate playlist selection without deleting the stored playlist in IndexedDB
    const normId = video.id.replace(/^local-/, '');
    const inCurrentPlaylist = playlist.items.some(it => 
      it.id === video.id || it.id === normId || it.fingerprint === video.id || it.fingerprint === normId
    );
    if (!inCurrentPlaylist) {
      setPlaylistIndex(-1);
    }
    
    const source = video.sourceType || getVideoSourceType(video);
    const videoWithSource: VideoItem = {
      ...video,
      sourceType: source
    };

    if (videoWithSource.type === 'online_movie' || videoWithSource.type === 'online_tv' || videoWithSource.type === 'online_anime') {
      setVideos(prev => mergeOrAddVideo(prev, videoWithSource));
      setPlayingVideo(videoWithSource);
      return;
    }

    try {
      const hasCues = videoWithSource.subtitleTracks && videoWithSource.subtitleTracks.some(t => t.cues && t.cues.length > 0);
      if (!hasCues) {
        const cachedSubs = getEmbedSubtitlesSync(videoWithSource);
        if (cachedSubs && cachedSubs.length > 0) {
          videoWithSource.subtitleTracks = cachedSubs;
        }
      }

      if (videoWithSource.type === 'url') {
        setVideos(prev => mergeOrAddVideo(prev, videoWithSource));
        setPlayingVideo(videoWithSource);
        return;
      }

      if (videoWithSource.type === 'local') {
        if (videoWithSource.localFilePath) {
          const useIdStream = settings.storageMode === 'file' && settings.userId && settings.userId !== 'local' && !settings.userId.startsWith('local_');
          const streamUrl = (useIdStream && !videoWithSource.id.startsWith('url-'))
            ? `${BACKEND_ORIGIN}/local-video-stream?id=${encodeURIComponent(videoWithSource.id)}&path=${encodeURIComponent(videoWithSource.localFilePath)}`
            : `${BACKEND_ORIGIN}/local-video-stream?path=${encodeURIComponent(videoWithSource.localFilePath)}`;
          const updated = {
            ...videoWithSource,
            url: streamUrl
          };
          setVideos(prev => mergeOrAddVideo(prev, updated));
          setPlayingVideo(updated);
          return;
        }

        if (!videoWithSource.file && videoWithSource.url && !videoWithSource.url.startsWith('blob:')) {
          setVideos(prev => mergeOrAddVideo(prev, videoWithSource));
          setPlayingVideo(videoWithSource);
          return;
        }

        if (videoWithSource.file) {
          let readable = false;
          try {
            await videoWithSource.file.slice(0, 1).arrayBuffer();
            readable = true;
          } catch (e) {
            console.warn('Local file object in state is no longer readable:', e);
          }

          if (readable) {
            if (videoWithSource.url && videoWithSource.url.startsWith('blob:')) {
              try {
                URL.revokeObjectURL(videoWithSource.url);
              } catch (e) {}
            }
            const newBlobUrl = URL.createObjectURL(videoWithSource.file);
            const updatedVideo = {
              ...videoWithSource,
              url: newBlobUrl
            };
            setVideos(prev => mergeOrAddVideo(prev, updatedVideo));
            setPlayingVideo(updatedVideo);
            return;
          }
        }

        // 1. Check if item exists in currently loaded playlist items
        if (playlist && playlist.items && playlist.items.length > 0) {
          const normId = video.id.replace(/^local-/, '');
          const pIdx = playlist.items.findIndex(it => 
            it.id === video.id ||
            it.id === normId ||
            it.fingerprint === video.id ||
            it.fingerprint === normId ||
            (video.fileName && (it.name === video.fileName || it.title === video.fileName)) ||
            (video.title && (it.title === video.title || it.name === video.title))
          );
          if (pIdx >= 0) {
            await playIndex(pIdx);
            return;
          }
        }

        // 2. Check if item exists in any other loaded playlist
        if (allPlaylists && allPlaylists.length > 0) {
          const normId = video.id.replace(/^local-/, '');
          for (const pl of allPlaylists) {
            const pIdx = pl.items.findIndex(it =>
              it.id === video.id ||
              it.id === normId ||
              (video.fileName && it.name === video.fileName) ||
              (video.title && (it.name.startsWith(video.title) || it.name === video.title))
            );
            if (pIdx >= 0) {
              if (switchPlaylist) {
                await switchPlaylist(pl.id);
                await playIndex(pIdx);
                return;
              }
            }
          }
        }

        // 3. Try to load handle from IndexedDB across all possible key aliases
        const candidateKeys = [
          videoWithSource.id,
          videoWithSource.id.replace(/^local-/, ''),
          `local-${videoWithSource.id}`,
          (videoWithSource as any).fingerprint,
          videoWithSource.fileName,
          videoWithSource.title
        ].filter(Boolean) as string[];

        for (const key of candidateKeys) {
          try {
            const handle = await getFileHandle(key);
            if (handle) {
              const hasPermission = await verifyPermission(handle);
              if (hasPermission) {
                const file = await handle.getFile();
                let fileReadable = false;
                try {
                  await file.slice(0, 1).arrayBuffer();
                  fileReadable = true;
                } catch (e) {
                  console.warn('File retrieved from IndexedDB handle is not readable:', e);
                }

                if (fileReadable) {
                  let probedStreams = videoWithSource.streams;
                  let probedDuration = videoWithSource.duration;
                  let probedFormat = videoWithSource.format;
                  let probedSeekMap = videoWithSource.seekMap;
                  let probedTimecodeScale = videoWithSource.timecodeScale;
                  if (!probedStreams) {
                    const probed = await fastProbeMediaFile(file);
                    if (probed.streams) probedStreams = probed.streams;
                    if (probed.duration && !probedDuration) probedDuration = probed.duration;
                    if (probed.format && !probedFormat) probedFormat = probed.format;
                    if (probed.seekMap && !probedSeekMap) probedSeekMap = probed.seekMap;
                    if (probed.timecodeScale) probedTimecodeScale = probedTimecodeScale || probed.timecodeScale;
                  }
                  const blobUrl = URL.createObjectURL(file);
                  const updated = {
                    ...videoWithSource,
                    url: blobUrl,
                    file: file,
                    streams: probedStreams,
                    duration: probedDuration,
                    format: probedFormat,
                    seekMap: probedSeekMap,
                    timecodeScale: probedTimecodeScale
                  };
                  setVideos(prev => {
                    const filtered = prev.filter(v => v.id !== videoWithSource.id);
                    return mergeOrAddVideo(filtered, updated);
                  });
                  setPlayingVideo(updated);
                  return;
                }
              }
            }
          } catch (err) {
            console.error(`IndexedDB handle check for key "${key}" failed:`, err);
          }
        }

        // 4. File handle requires user gesture to restore access — mount player immediately
        // so user enters the player view directly and clicks "Resume Playback"
        pendingLocalReassociateIdRef.current = video.id;
        setVideos(prev => mergeOrAddVideo(prev, videoWithSource));
        setPlayingVideo(videoWithSource);
        return;
      }
    } catch (err) {
      console.error('Playback re-association failed:', err);
    } finally {
      isPickerOpenRef.current = false;
    }
  };
  const syncVideoToTraktHistory = async (video: VideoItem, e?: React.MouseEvent, ignoreCheck = false) => {
    if (e) e.stopPropagation();
    if (video.hasScrobbledTrakt && !ignoreCheck) {
      setRewatchVideoTarget(video);
      setIsRewatchModalOpen(true);
      return;
    }
    try {
      const token = settings.traktAccessToken;
      if (!token) {
        addToast("Trakt Sync: Please log in to Trakt.tv first", "warning");
        return;
      }

      const historyResult = await syncTraktHistory(video, token);
      if (historyResult.ok) {
        handleUpdateVideo((prev) => ({
          ...prev,
          hasScrobbledTrakt: true,
          ...(historyResult.tmdbId ? { tmdbId: historyResult.tmdbId } : {})
        }), false, video.id, true);

        let finalMessage = historyResult.message;

        // Sync rating to Trakt if present
        const userRating = video.rating;
        if (userRating && userRating > 0) {
          const ratingResult = await syncTraktRating(video, userRating, token);
          if (ratingResult.ok) {
            finalMessage += ` & Rated (${userRating <= 5 ? userRating * 2 : userRating}/10)`;
          } else {
            console.warn(`[Trakt Rating Sync] ${ratingResult.message}`);
          }
        }

        addToast(finalMessage, "success");
      } else {
        addToast(historyResult.message, "error");
      }
    } catch (err) {
      console.error(err);
      addToast("Trakt Sync Error: Connection failed", "error");
    }
  };

  const handleRemoveVideo = async (id: string, e?: React.MouseEvent) => {
    if (e?.stopPropagation) {
      e.stopPropagation();
    }
    const removedItem = videos.find(v => v.id === id);
    setVideos(prev => prev.filter(v => v.id !== id));
    try {
      await removeFileHandle(id);
    } catch (err) {
      console.error('Failed to remove file handle from IndexedDB:', err);
    }
    if (playingVideo && playingVideo.id === id) {
      setPlayingVideo(null);
    }
    if (removedItem) {
      addToast('Removed from history', 'success', {
        actionLabel: 'Undo',
        onAction: () => {
          setVideos(prev => [removedItem, ...prev]);
        }
      });
    }
  };

  const handleRateVideo = (id: string, rating: number) => {
    try {
      const stored = JSON.parse(localStorage.getItem('valor_ratings') || '{}');
      stored[id] = rating;
      const normId = id.replace(/^local-/, '');
      stored[normId] = rating;
      localStorage.setItem('valor_ratings', JSON.stringify(stored));
    } catch {}

    setVideos(prev => {
      const updated = prev.map(v => {
        if (v.id === id || v.id === `local-${id}` || v.id.replace(/^local-/, '') === id) {
          return { ...v, rating, userRating: rating };
        }
        return v;
      });
      try {
        const activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
        const videosKey = activeUserId === 'local' ? 'valor_videos' : `valor_videos_${activeUserId}`;
        localStorage.setItem(videosKey, JSON.stringify(updated.map(v => ({ ...v, file: undefined, url: '' }))));
      } catch (e) {
        console.warn('Failed to save rated video to storage:', e);
      }
      return updated;
    });

    addToast(`Rated ${rating} star${rating > 1 ? 's' : ''}`, 'success');
  };

  const processRemoteUrl = async (url: string, isLocalFile = false, titleHint?: string, skipCollection = false) => {
    const input = !skipCollection && !isLocalFile && classify(url);
    if (input) return collections.open(input, () => void processRemoteUrl(url,false,titleHint,true));
    setIsProcessing(true);
    setProcessingUrl(url);
    setProcessingTitle(titleHint || '');
    setProcessingStep('Validating security protocols...');
    
    let localPathVal: string | undefined = undefined;
    if (url.includes('path=')) {
      try {
        const u = new URL(url);
        const p = u.searchParams.get('path');
        if (p) {
          localPathVal = p;
        }
      } catch {}
    }

    const getResumeTimeFromMatch = (match?: VideoItem): number | undefined => {
      const time = match?.currentTime || 0;
      return time > 5 ? time : undefined;
    };
    
    try {
      const urlId = `url-${Date.now()}`;
      // Tighten up URL security - enforce HTTP/HTTPS to prevent protocol-based injection/SSRF/file disclosure
      let parsed: URL;
      try {
        parsed = new URL(url);
        if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
          throw new Error('Unsupported URL protocol. Only HTTP and HTTPS protocols are allowed.');
        }
      } catch (err: any) {
        alert(err.message || 'Invalid URL format. Please enter a valid HTTP or HTTPS address.');
        setIsProcessing(false);
        setProcessingStep('');
        return;
      }

      setProcessingStep('Checking connection capabilities...');
      const capabilities = await detectUrlCapabilities(url);
      
      if (!capabilities.supported) {
        const parsedInfo = classifyVideoTitle(titleHint || localPathVal || url);
        let title = parsedInfo.displayTitle || parsedInfo.cleanTitle || 'Remote Stream';
        const expectedSource: 'local' | 'remote' = isLocalFile ? 'local' : 'remote';
        
        // Match history by normalized identity with source
        let match: VideoItem | undefined = undefined;
        try {
          const activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
          const videosKey = activeUserId === 'local' ? 'valor_videos' : `valor_videos_${activeUserId}`;
          const savedHistory = localStorage.getItem(videosKey);
          if (savedHistory) {
            const parsedHistory = JSON.parse(savedHistory) as VideoItem[];
            const targetIden = getVideoIdentity(title, expectedSource);
            match = parsedHistory.find(v => getVideoIdentity(v) === targetIden);
          }
        } catch (e) {}

        let probingError: string | undefined = undefined;
        if (capabilities.statusCode === 404) {
          probingError = 'The file server responded with a status of 404 (Not Found). The file does not exist at this URL.';
        } else if (capabilities.authRequired || capabilities.statusCode === 401) {
          probingError = undefined;
          capabilities.authRequired = true;
        } else if (capabilities.isCorsBlocked) {
          probingError = 'The remote server blocks cross-origin byte access (CORS).';
        } else {
          probingError = capabilities.error || undefined;
        }

        const nativeItem: VideoItem = {
          id: match ? match.id : urlId,
          title,
          url,
          type: isLocalFile ? 'local' : 'url',
          sourceType: expectedSource,
          isRemote: !isLocalFile,
          authRequired: capabilities.authRequired,
          fileName: isLocalFile ? title : undefined,
          containerType: 'unknown',
          audioTracks: match ? match.audioTracks : [],
          subtitleTracks: match ? match.subtitleTracks : [],
          playbackMode: isLocalFile ? 'native' : undefined,
          probingError,
          localFilePath: localPathVal,
          currentTime: 0,
          resumeTime: getResumeTimeFromMatch(match),
          lastPlayedDate: new Date().toISOString(),
          playedDates: match ? Array.from(new Set([...(match.playedDates || []), new Date().toISOString()])) : [new Date().toISOString()],
          rating: match ? match.rating : undefined,
          totalTimeWatched: match ? match.totalTimeWatched : undefined,
          timeToFinish: match ? match.timeToFinish : undefined
        };
        setVideos(prev => mergeOrAddVideo(prev, nativeItem));
        setPlayingVideo(nativeItem);
        setIsProcessing(false);
        setProcessingStep('');
        return;
      }

      setProcessingStep('Initializing connection...');
      const byteSource = new HttpByteSource(url);
      const cachedSource = new CachedByteSource(byteSource);

      setProcessingStep('Probing stream format...');
      const container = await probeContainer(cachedSource);

      let duration = 'Unknown';
      let format: string = container;
      let streams: any[] = [];
      let seekMap: any[] = [];
      let hlsPlaylist: any = null;
      let timecodeScale: number | undefined = undefined;

      if (container === 'hls') {
        setProcessingStep('Parsing HLS manifest...');
        const isCross = typeof window !== 'undefined' && new URL(url, window.location.href).origin !== window.location.origin;
        const hlsFetchUrl = isCross ? getBackendProxyUrl(url) : url;
        const res = await fetch(hlsFetchUrl, {
          headers: isCross ? getProxyHeaders(url) : undefined
        });
        if (!res.ok) {
          throw new Error(`Failed to fetch HLS manifest, status: ${res.status}`);
        }
        const manifestText = await res.text();
        hlsPlaylist = parseHlsManifest(manifestText, url);
        if (hlsPlaylist.segments.length > 0) {
          const totalDur = hlsPlaylist.segments.reduce((acc: number, s: any) => acc + s.duration, 0);
          duration = formatTime(totalDur);
        }
        format = 'hls';
      } else if (container === 'mp4') {
        setProcessingStep('Parsing MP4 structure...');
        const mp4Info = await parseMp4(cachedSource);
        duration = formatTime(mp4Info.duration);
        seekMap = mp4Info.tracks[0]?.seekMap?.timeToOffset || [];
        
        setProcessingStep('Analyzing video streams...');
        if (!ffmpegService.isReady()) {
          await ffmpegService.load(urlId);
        }
        const probeResult = await ffmpegService.probeRemoteHeader(url, '.mp4', cachedSource);
        streams = probeResult.streams;
      } else if (container === 'mkv') {
        setProcessingStep('Parsing MKV headers...');
        const mkvInfo = await parseMkv(cachedSource);
        duration = formatTime(mkvInfo.duration);
        seekMap = mkvInfo.seekMap || [];
        timecodeScale = mkvInfo.timecodeScale;
        
        setProcessingStep('Analyzing video streams...');
        if (!ffmpegService.isReady()) {
          await ffmpegService.load(urlId);
        }
        const probeResult = await ffmpegService.probeRemoteHeader(url, '.mkv', cachedSource);
        streams = probeResult.streams;
      } else {
        setProcessingStep('Probing headers...');
        try {
          if (!ffmpegService.isReady()) {
            await ffmpegService.load(urlId);
          }
          const ext = url.split('.').pop()?.split('?')[0] || 'mp4';
          const probeResult = await ffmpegService.probeRemoteHeader(url, `.${ext}`, cachedSource);
          streams = probeResult.streams;
          duration = probeResult.duration;
          format = probeResult.format;
        } catch (e) {
          console.warn('FFmpeg probe failed on unknown format, using raw URL', e);
        }
      }

      const audioTracks: CustomAudioTrack[] = [];
      const subtitleTracks: CustomSubtitleTrack[] = [];

      const parsedInfo = classifyVideoTitle(titleHint || localPathVal || url);
      let title = parsedInfo.displayTitle || parsedInfo.cleanTitle || 'Remote Stream';
      const expectedSource: 'local' | 'remote' = isLocalFile ? 'local' : 'remote';
      
      // Match history by normalized identity with source
      let match: VideoItem | undefined = undefined;
      try {
        const activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
        const videosKey = activeUserId === 'local' ? 'valor_videos' : `valor_videos_${activeUserId}`;
        const savedHistory = localStorage.getItem(videosKey);
        if (savedHistory) {
          const parsedHistory = JSON.parse(savedHistory) as VideoItem[];
          const targetIden = getVideoIdentity(title, expectedSource);
          match = parsedHistory.find(v => getVideoIdentity(v) === targetIden);
        }
      } catch (e) {}

      const videoItem: VideoItem = {
        id: match ? match.id : urlId,
        title,
        url,
        type: isLocalFile ? 'local' : 'url',
        sourceType: expectedSource,
        isRemote: !isLocalFile,
        fileName: isLocalFile ? title : undefined,
        containerType: container,
        seekMap,
        hlsPlaylist,
        duration: duration !== 'Unknown' ? duration : undefined,
        format,
        streams,
        audioTracks: match ? match.audioTracks : audioTracks,
        subtitleTracks: match ? match.subtitleTracks : subtitleTracks,
        currentTime: 0,
        resumeTime: getResumeTimeFromMatch(match),
        timecodeScale,
        playbackMode: 'advanced',
        lastPlayedDate: new Date().toISOString(),
        localFilePath: localPathVal,
        playedDates: match ? Array.from(new Set([...(match.playedDates || []), new Date().toISOString()])) : [new Date().toISOString()],
        rating: match ? match.rating : undefined,
        totalTimeWatched: match ? match.totalTimeWatched : undefined,
        timeToFinish: match ? match.timeToFinish : undefined
      };

      setVideos(prev => mergeOrAddVideo(prev, videoItem));
      setPlayingVideo(videoItem);
    } catch (err: any) {
      console.warn('Failed to process remote URL under Advanced Mode, falling back to Native Mode:', err);
      
      let probingError = '';
      const errStr = String(err);
      if (errStr.includes('status: 403')) {
        probingError = 'The file server responded with a status of 403 (Forbidden). The file URL might not be supported by the source (e.g. blocks hotlinking or CORS range requests).';
      } else if (errStr.includes('status: 404')) {
        probingError = 'The file server responded with a status of 404 (Not Found). The file does not exist at this URL.';
      } else if (errStr.includes('status: 5')) {
        probingError = 'The file server returned a 5xx server error.';
      } else if (errStr.includes('Failed to fetch')) {
        probingError = 'The request was blocked by a network or CORS restriction from the file server.';
      } else {
        probingError = err?.message || errStr;
      }

      const parsedInfo = classifyVideoTitle(titleHint || localPathVal || url);
      let title = parsedInfo.displayTitle || parsedInfo.cleanTitle || 'Remote Stream';
      const expectedFallbackSource: 'local' | 'remote' = isLocalFile ? 'local' : 'remote';
      
      // Match history by normalized identity with source
      let match: VideoItem | undefined = undefined;
      try {
        const activeUserId = localStorage.getItem('valor_active_user_id') || 'local';
        const videosKey = activeUserId === 'local' ? 'valor_videos' : `valor_videos_${activeUserId}`;
        const savedHistory = localStorage.getItem(videosKey);
        if (savedHistory) {
          const parsedHistory = JSON.parse(savedHistory) as VideoItem[];
          const targetIden = getVideoIdentity(title, expectedFallbackSource);
          match = parsedHistory.find(v => getVideoIdentity(v) === targetIden);
        }
      } catch (e) {}

      const fallbackItem: VideoItem = {
        id: match ? match.id : `url-${Date.now()}`,
        title,
        url,
        type: isLocalFile ? 'local' : 'url',
        sourceType: expectedFallbackSource,
        isRemote: !isLocalFile,
        fileName: isLocalFile ? title : undefined,
        containerType: 'unknown',
        audioTracks: match ? match.audioTracks : [],
        subtitleTracks: match ? match.subtitleTracks : [],
        playbackMode: isLocalFile ? 'native' : undefined,
        probingError: probingError || undefined,
        currentTime: 0,
        resumeTime: getResumeTimeFromMatch(match),
        lastPlayedDate: new Date().toISOString(),
        playedDates: match ? Array.from(new Set([...(match.playedDates || []), new Date().toISOString()])) : [new Date().toISOString()],
        rating: match ? match.rating : undefined,
        totalTimeWatched: match ? match.totalTimeWatched : undefined,
        timeToFinish: match ? match.timeToFinish : undefined
      };
      setVideos(prev => mergeOrAddVideo(prev, fallbackItem));
      setPlayingVideo(fallbackItem);
    } finally {
      setIsProcessing(false);
      setProcessingStep('');
      setProcessingUrl('');
    }
  };

  // URL / Path Form submit handler
  const handleUrlSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!videoUrl) return;
    let url = videoUrl.trim();
    if (/^magnet:/i.test(url)) { setVideoUrl(''); collections.open({torrent:url}); return; }
    
    // Check if it is a local path rather than a URL
    const isUrl = url.startsWith('http://') || url.startsWith('https://');
    let isLocalFile = false;
    if (!isUrl) {
      // It is a local path! Convert it to local-video-stream URL served by our backend
      url = `http://127.0.0.1:50001/local-video-stream?path=${encodeURIComponent(url)}`;
      isLocalFile = true;
    }
    
    setVideoUrl('');
    await processRemoteUrl(url, isLocalFile);
  };

  // Verify file access permissions for playlist & local media
  useEffect(() => {
    let active = true;
    const verifyAccess = async () => {
      if (!playlist.items || playlist.items.length === 0) {
        if (active) setIsFilesAccessExpired(false);
        return;
      }

      let isGranted = false;
      try {
        if (playlist.rootHandle && 'queryPermission' in playlist.rootHandle) {
          const q = await (playlist.rootHandle as any).queryPermission({ mode: 'read' });
          if (q === 'granted') isGranted = true;
        }
      } catch {}

      if (!isGranted) {
        const target = playlist.items[playlist.currentIndex >= 0 ? playlist.currentIndex : 0] || playlist.items[0];
        if (target) {
          try {
            if (target.handle && 'queryPermission' in target.handle) {
              const q = await (target.handle as any).queryPermission({ mode: 'read' });
              if (q === 'granted') isGranted = true;
            } else {
              const id = target.id || (target as any).fingerprint;
              const h = await getFileHandle(id);
              if (h && 'queryPermission' in h) {
                const q = await (h as any).queryPermission({ mode: 'read' });
                if (q === 'granted') isGranted = true;
              }
            }
          } catch {}
        }
      }

      if (active) {
        const isFileObjCheck = (obj: any): obj is File => obj instanceof File || (obj && typeof obj.size === 'number' && typeof obj.slice === 'function');
        const hasInMemoryFile = playingVideo && isFileObjCheck(playingVideo.file);
        if (!isGranted && !hasInMemoryFile) {
          setIsFilesAccessExpired(true);
        } else {
          setIsFilesAccessExpired(false);
        }
      }
    };

    verifyAccess();
    return () => { active = false; };
  }, [playlist.items, playlist.rootHandle, playlist.currentIndex, playingVideo]);

  // Request file access permission and resume where left off at saved timestamp
  const handleContinueWhereLeftOff = useCallback(async (targetVideoId?: string) => {
    const activeItem = (targetVideoId ? playlist.items.find(it => it.id === targetVideoId || it.fingerprint === targetVideoId) : null)
      || playlist.items[playlist.currentIndex >= 0 ? playlist.currentIndex : 0]
      || playlist.items[0];

    const targetVideo = (targetVideoId && playingVideo?.id === targetVideoId ? playingVideo : null)
      || playingVideo
      || (activeItem ? {
          id: activeItem.id || activeItem.fingerprint,
          title: activeItem.title || activeItem.name,
          fileName: activeItem.name || activeItem.fileName,
          type: 'local' as const,
          duration: activeItem.duration || '0',
          currentTime: activeItem.savedTime || 0,
        } : null);

    if (!targetVideo && !activeItem) return;

    const targetId = targetVideoId || targetVideo?.id || activeItem?.id || (activeItem as any)?.fingerprint;
    const savedTime = (targetVideo ? getMediaTimestamp(targetVideo) : 0)
      || (activeItem ? (activeItem.savedTime || getMediaTimestamp({ id: targetId, fileName: activeItem.name, title: activeItem.title } as any)) : 0)
      || ((targetVideo as any)?.currentTime || 0)
      || 0;

    pendingLocalReassociateIdRef.current = targetId;

    // 1. Try root directory handle first if available
    if (playlist.rootHandle && 'requestPermission' in playlist.rootHandle) {
      try {
        const perm = await (playlist.rootHandle as any).requestPermission({ mode: 'read' }).catch(() => 'denied');
        if (perm === 'granted') {
          if (activeItem) {
            const file = await resolveFile(activeItem, playlist.rootHandle);
            if (file) {
              setIsFilesAccessExpired(false);
              await processLocalVideo(file, targetId, activeItem.handle);
              return;
            }
          }
        }
      } catch (e) {
        console.warn('[handleContinueWhereLeftOff] rootHandle permission error:', e);
      }
    }

    // 2. Try candidate keys in IndexedDB handle store or item.handle
    const candidateKeys = [
      targetId,
      targetId?.replace(/^local-/, ''),
      `local-${targetId}`,
      targetVideo?.fileName,
      targetVideo?.title,
      activeItem?.name,
      activeItem?.fileName,
      activeItem?.title
    ].filter(Boolean) as string[];

    for (const k of candidateKeys) {
      try {
        const handle = (activeItem && activeItem.handle) || await getFileHandle(k);
        if (handle && 'requestPermission' in handle) {
          const perm = await (handle as any).requestPermission({ mode: 'read' }).catch(() => 'denied');
          if (perm === 'granted') {
            const file = await handle.getFile();
            setIsFilesAccessExpired(false);
            await processLocalVideo(file, targetId, handle);
            return;
          }
        }
      } catch (e) {
        console.warn('[handleContinueWhereLeftOff] Handle requestPermission failed for:', k, e);
      }
    }

    // 3. Fallback: prompt with file picker
    if ('showOpenFilePicker' in window) {
      try {
        const [handle] = await (window as any).showOpenFilePicker({
          types: [{
            description: 'Video Files',
            accept: {
              'video/mp4': ['.mp4', '.m4v'],
              'video/webm': ['.webm'],
              'video/x-matroska': ['.mkv'],
              'video/quicktime': ['.mov'],
              'video/x-msvideo': ['.avi']
            }
          }]
        });
        const file = await handle.getFile();
        setIsFilesAccessExpired(false);
        await processLocalVideo(file, targetId, handle);
        return;
      } catch (pickerErr: any) {
        if (pickerErr?.name === 'AbortError') return;
      }
    }

    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'video/*,.mp4,.mkv,.webm,.mov,.avi,.m4v';
    input.style.display = 'none';
    input.onchange = async () => {
      if (input.files && input.files[0]) {
        const file = input.files[0];
        setIsFilesAccessExpired(false);
        await processLocalVideo(file, targetId);
      }
      input.remove();
    };
    document.body.appendChild(input);
    input.click();
  }, [playlist, playingVideo]);

  const isFileObj = (obj: any): obj is File => obj instanceof File || (obj && typeof obj.size === 'number' && typeof obj.slice === 'function');
  const isPlayable = playingVideo && (
    playingVideo.type !== 'local' || 
    playingVideo.localFilePath || 
    isFileObj(playingVideo.file) || 
    (playingVideo as any).hasHandle || 
    (playingVideo.url && !playingVideo.url.startsWith('blob:'))
  );

  // If playing, render VideoPlayer fullscreen.
  // Always render the player when playingVideo exists — the lock overlay handles
  // file reassociation for unplayable local videos (dead blob URLs).
  if (playingVideo) {
    if (playingVideo.type === 'online_movie' || playingVideo.type === 'online_tv' || playingVideo.type === 'online_anime') {
      return (
        <OnlineVideoPlayer
          video={playingVideo}
          userId={settings.userId}
          profileName={settings.profileName || 'Local Profile'}
          onBack={() => {
            setPlayingVideo(null);
            window.history.replaceState({}, document.title, window.location.pathname);
          }}
          onUpdateVideo={handleUpdateVideo}
          hideUIOverlays={settings.hideUIOverlays}
          toastDuration={settings.toastDuration}
          disableAnimations={settings.disableAnimations}
          showPlayButton={settings.showPlayButton}
          showTimeDisplay={settings.showTimeDisplay}
          showPlayBar={settings.showPlayBar}
          showVolumeControl={settings.showVolumeControl}
          showFullscreen={settings.showFullscreen}
          historySaveInterval={settings.historySaveInterval}
          saveVolume={settings.saveVolume}
          allowUiSkipping={settings.allowUiSkipping}
          blockSeekingCompletely={settings.blockSeekingCompletely}
          autoSkipIntroOutro={settings.autoSkipIntroOutro}
          autoSkipSexScenes={settings.autoSkipSexScenes}
          lockModeActive={settings.lockModeActive}
          uiHideTimeout={settings.uiHideTimeout}
          tmdbApiKey={settings.tmdbApiKey}
          customLoaderUrl={settings.customLoaderUrl}
          customLoaderType={settings.customLoaderType}
          spinnerPreset={settings.spinnerPreset}
        />
      );
    }

    const playerProps = {
      playerType: playerForTheme(settings.theme, settings.playerType),
      video: playingVideo,
      userId: settings.userId,
      profileName: settings.profileName || 'Local Profile',
      onBack: () => {
        collections.reset();
        setPlayingVideo(null);
        // Clear query parameter when returning to library
        window.history.replaceState({}, document.title, window.location.pathname);
      },
      onUpdateVideo: handleUpdateVideo,
      hideUIOverlays: settings.hideUIOverlays,
      customLoaderUrl: settings.customLoaderUrl,
      customLoaderType: settings.customLoaderType,
      spinnerPreset: settings.spinnerPreset,
      hideVideoName: settings.hideVideoName,
      uiHideTimeout: settings.uiHideTimeout,
      toastDuration: settings.toastDuration,
      disableAnimations: settings.disableAnimations,
      pauseOnFocusChange: settings.pauseOnFocusChange,
      focusOnClick: (settings as any).focusOnClick !== false && (settings as any).focusOnClickNoPause !== false,
      focusOnClickNoPause: (settings as any).focusOnClickNoPause !== false && (settings as any).focusOnClick !== false,
      showPlayButton: settings.showPlayButton,
      showTimeDisplay: settings.showTimeDisplay,
      showPlayBar: settings.showPlayBar,
      showVolumeControl: settings.showVolumeControl,
      showFullscreen: settings.showFullscreen,
      subSettings: settings.subSettings,
      historySaveInterval: settings.historySaveInterval,
      saveVolume: settings.saveVolume,
      ratingThreshold: settings.ratingThreshold,
      getOverlayDataFromTmdb: settings.getOverlayDataFromTmdb !== false,
      overlayPosition: settings.overlayPosition || 'bottom-left',
      overlayShowBackground: settings.overlayShowBackground !== false,
      overlayShowRating: settings.overlayShowRating !== false,
      overlayShowOverview: settings.overlayShowOverview !== false,
      overlayActiveTime: typeof settings.overlayActiveTime === 'number' ? settings.overlayActiveTime : 10,
      openSubtitlesApiKey: settings.openSubtitlesApiKey,
      allowUiSkipping: settings.allowUiSkipping,
      blockSeekingCompletely: settings.blockSeekingCompletely,
      autoSkipIntroOutro: settings.autoSkipIntroOutro,
      autoSkipSexScenes: settings.autoSkipSexScenes,
      lockModeActive: settings.lockModeActive,
      actionModes: settings.actionModes,
      settingsOrder: settings.settingsOrder,
      radialMenuConfig: settings.radialMenuConfig,
      cacheSettings: settings.cacheSettings,
      onUpdateCacheSettings: (newCacheSettings: Partial<CacheSettings>) => {
        const updated = {
          ...settings,
          cacheSettings: {
            ...settings.cacheSettings,
            ...newCacheSettings
          }
        };
        setSettings(updated);
        saveSettingsToStorage(updated);
      },
      onUpdateSubSettings: (newSubSettings: any) => {
        const updated = {
          ...settings,
          subSettings: {
            ...settings.subSettings,
            ...newSubSettings
          }
        };
        setSettings(updated);
        try {
          localStorage.setItem('valor_sub_settings', JSON.stringify(updated.subSettings));
        } catch {}
        saveSettingsToStorage(updated);
      },
      onUpdateSettings: (updatedSettings: any) => {
        setSettings(prev => {
          const updated = { ...prev, ...updatedSettings };
          saveSettingsToStorage(updated);
          return updated;
        });
      },
      onOpenFile: async (file: File) => {
        await processLocalVideo(file);
      },
      onOpenUrl: async (url: string) => {
        await processRemoteUrl(url, false);
      },
      onAddToPlaylist: async (file: File) => {
        const fp = makeFingerprint(file);
        const item = await buildPlaylistItem(file);
        addPlaylistItems([item], true);
        // Also process so it appears in history
        await processLocalVideo(file, fp);
      },
      onPlayVideo: (video: VideoItem) => {
        handlePlayVideo(video);
      },
      onReassociate: async (videoId: string) => {
        await handleContinueWhereLeftOff(videoId);
      }
    };

    if (playingVideo.isRemote) {
      return (
        <>
        {collections.modal}
        <RemoteVideoPlayer
          onNetworkSource={url => { setPlayingVideo(null); collections.reset(); void processRemoteUrl(url); }}
          collectionControls={collections.controls}
          onCollectionNext={collections.next}
          key={playingVideo.id}
          {...playerProps}
        />
        </>
      );
    } else {
      // ── Playlist-aware local player render ──────────────────────────────
      const normPlayingId = playingVideo.id.replace(/^local-/, '');
      const currentPlaylistIdx = playlist.items.findIndex(
        it => it.id === playingVideo.id ||
              it.fingerprint === playingVideo.id ||
              it.id === normPlayingId ||
              it.fingerprint === normPlayingId ||
              (playingVideo.fileName && (it.name === playingVideo.fileName || it.title === playingVideo.fileName)) ||
              (playingVideo.title && (it.title === playingVideo.title || it.name === playingVideo.title))
      );
      const hasNext = currentPlaylistIdx >= 0
        ? playlistNextIndex(currentPlaylistIdx) >= 0
        : false;
      const hasPrev = currentPlaylistIdx > 0;

      const handlePlaylistEnded = () => {
        const next = currentPlaylistIdx >= 0
          ? playlistNextIndex(currentPlaylistIdx)
          : -1;
        if (next >= 0) {
          playIndex(next);
        } else {
          // Repeat off and no next item → idle
          setPlayingVideo(null);
          setPlaylistIndex(-1);
        }
      };

      const handlePlaylistNext = () => {
        const next = currentPlaylistIdx >= 0
          ? playlistNextIndex(currentPlaylistIdx)
          : -1;
        if (next >= 0) playIndex(next);
      };

      const handlePlaylistPrev = () => {
        // If currentTime > 3s the player restarts; < 3s we go to previous
        // The player checks this internally and calls onPrev or resets
        const prev = currentPlaylistIdx > 0
          ? playlistPrevIndex(currentPlaylistIdx)
          : -1;
        if (prev >= 0) playIndex(prev);
      };

      return (
        <LocalVideoPlayer 
          key={playingVideo.id}
          {...playerProps}
          isPermissionExpired={isFilesAccessExpired}
          onContinueWhereLeftOff={() => handleContinueWhereLeftOff(playingVideo.id)}
          playlist={playlist}
          onPlaylistEnded={handlePlaylistEnded}
          onPlaylistNext={handlePlaylistNext}
          onPlaylistPrev={handlePlaylistPrev}
          onPlaylistPrefetchNext={handlePlaylistPrefetchNext}
          autoNextCountdown={5}
          onFinishSession={handleFinishSession}
          whenFinished={(settings as any).whenFinished || 'home'}
          playbackFinishDelay={(settings as any).playbackFinishDelay ?? 5}
          onOpenFile={handleSelectLocalFile}
          onOpenNetworkStream={handleOpenNetworkStream}
          onAddToPlaylist={handleAddToPlaylist}
          onPlayIndex={playIndex}
          onTogglePlaylistPanel={() => setShowPlaylistPanel(p => !p)}
          onTimelineOnlyChange={(isTimeline) => {
            if (isTimeline) setShowPlaylistPanel(false);
          }}
          playlistIndex={currentPlaylistIdx}
          isPlaylistOpen={showPlaylistPanel}
          onClosePlaylistPanel={() => setShowPlaylistPanel(false)}
        >
          {/* Playlist slide-in panel */}
          <PlaylistPanel
            playlist={playlist}
            allPlaylists={allPlaylists}
            currentFP={playingVideo.id}
            isOpen={showPlaylistPanel}
            isPermissionExpired={isFilesAccessExpired}
            onContinueWhereLeftOff={() => handleContinueWhereLeftOff()}
            onClose={() => setShowPlaylistPanel(false)}
            onPlayIndex={(i) => playIndex(i)}
            onRemoveItem={(fp) => {
              const newIdx = removePlaylistItem(fp, currentPlaylistIdx);
              if (playingVideo.id === fp) {
                if (newIdx >= 0 && newIdx < playlist.items.length - 1) {
                  playIndex(newIdx);
                } else {
                  setPlayingVideo(null);
                }
              }
            }}
            onClearAll={() => {
              clearPlaylist();
              setPlayingVideo(null);
            }}
            onReorder={(from, to) => {
              reorderPlaylistItem(from, to);
            }}
            onSetRepeat={(r) => setPlaylist(prev => ({ ...prev, repeat: r }))}
            onSetShuffle={(s) => setPlaylist(prev => ({ ...prev, shuffle: s }))}
            onSwitchPlaylist={async (id) => {
              const ok = await switchPlaylist(id);
              if (ok) addToast('Switched playlist', 'success');
            }}
            onRenamePlaylist={(newName, id) => {
              renamePlaylist(newName, id);
            }}
            onDeletePlaylist={(id) => {
              deletePlaylist(id);
              addToast('Deleted playlist', 'warning');
            }}
            onCreatePlaylist={(name) => {
              createNewPlaylist(name);
              addToast('Created new playlist', 'success');
            }}
            onLocateFile={handleLocateFile}
            formatTime={formatTime}
          />
          {/* Drop "Play now / Add to queue" prompt */}
          {pendingDropFiles && (
            <div
              style={{
                position: 'fixed', inset: 0,
                zIndex: 9995,
                display: 'flex', alignItems: 'center', justifyContent: 'center',
                background: 'rgba(0,0,0,0.6)',
                backdropFilter: 'blur(8px)',
              }}
              onClick={() => setPendingDropFiles(null)}
            >
              <div
                onClick={e => e.stopPropagation()}
                style={{
                  background: '#161616',
                  border: '1px solid rgba(255,255,255,0.1)',
                  borderRadius: 14,
                  padding: '24px 28px',
                  display: 'flex', flexDirection: 'column', gap: 12,
                  fontFamily: 'Outfit, sans-serif',
                  minWidth: 280,
                }}
              >
                <div style={{ fontSize: '1rem', fontWeight: 700, color: '#fff' }}>
                  Add to playlist?
                </div>
                <div style={{ fontSize: '0.82rem', color: 'rgba(255,255,255,0.6)' }}>
                  {pendingDropFiles.items[0]?.title}
                </div>
                <div style={{ display: 'flex', gap: 10, marginTop: 8 }}>
                  <button
                    onClick={pendingDropFiles.onPlayNow}
                    style={{
                      flex: 1, background: '#e50914', border: 'none',
                      color: '#fff', borderRadius: 8, padding: '10px',
                      cursor: 'pointer', fontWeight: 600, fontSize: '0.85rem',
                    }}
                  >
                    Play now
                  </button>
                  <button
                    onClick={pendingDropFiles.onAddToQueue}
                    style={{
                      flex: 1,
                      background: 'rgba(255,255,255,0.08)',
                      border: '1px solid rgba(255,255,255,0.12)',
                      color: '#fff', borderRadius: 8, padding: '10px',
                      cursor: 'pointer', fontWeight: 600, fontSize: '0.85rem',
                    }}
                  >
                    Add to queue
                  </button>
                </div>
              </div>
            </div>
          )}
        </LocalVideoPlayer>
      );
    }
  }



  if (!features.app.enabled) {
    return (
      <UnderConstructionPage
        isEntireApp
        message={features.app.maintenanceMessage}
        onRetry={() => {
          featureFlagService.setFeatureState('app', true, true);
          setFeatures({ ...featureFlagService.getFeatures() });
        }}
      />
    );
  }

  const actorProfile = localStorage.getItem('valor_active_user_id') || settings.userId || 'local';
  const isSidebarCollapsed = activeTab !== 'online' && (!!selectedActor || !!selectedDetailsMedia);

  return (
    <div className={`app-layout ${settings.disableAnimations ? 'no-animations' : ''} ${activeTab === 'settings' ? 'settings-active' : ''} ${isSidebarCollapsed ? 'sidebar-collapsed' : ''}`}>
      {/* Sidebar - Desktop and Tablet */}
      <Sidebar
        activeTab={activeTab}
        setActiveTab={setActiveTab}
        isSidebarCollapsed={isSidebarCollapsed}
        videos={videos}
        setSelectedActor={setSelectedActor}
        setSelectedDetailsMedia={setSelectedDetailsMedia}
        handlePlayVideo={handlePlayVideo}
        handleRemoveVideo={handleRemoveVideo}
      />

      {/* Floating Right Side Midways Live VCT Overlay */}
      <EsportsLiveOverlay />

      {/* Main Content Area */}
      {collections.modal}
      <div className="main-layout-wrapper">
        {/* Mobile Top Bar (<= 768px) */}
        <MobileTopBar
          onNavigateSettings={() => {
            setSelectedActor(null);
            setSelectedDetailsMedia(null);
            setActiveTab('settings');
          }}
          onNavigateHome={() => {
            setSelectedActor(null);
            setSelectedDetailsMedia(null);
            setActiveTab('home');
          }}
        />

        {/* Main Content Pane */}
        <Following key={actorProfile} profile={actorProfile} apiKey={settings.tmdbApiKey}>
        <main className="main-content full-width-details animate-fade-in">
              {activeTab === 'online' && (
                !features.onlineStream.enabled ? (
                  <UnderConstructionPage
                    featureName="Online Stream"
                    message={features.onlineStream.maintenanceMessage}
                    onBackHome={() => setActiveTab('home')}
                  />
                ) : (
                  <OnlineStreamPage
                    onStream={url => void processRemoteUrl(url)}
                    onSelectActor={handleOpenActorDetails}
                    onSelectMedia={handleOpenMediaDetails}
                    onPlayVideo={handlePlayVideo}
                    tmdbApiKey={settings.tmdbApiKey}
                    traktAccessToken={settings.traktAccessToken}
                    videos={videos}
                  />
                )
              )}
          {selectedActor ? (
            !features.onlineStream.enabled ? (
              <UnderConstructionPage
                featureName="Online Stream"
                message={features.onlineStream.maintenanceMessage}
                onBackHome={handleCloseDetails}
              />
            ) : (
              <ActorDetailsPage
                actorId={selectedActor.id}
                actorName={selectedActor.name}
                key={selectedActor.id}
                onBack={detailsHistory.length > 1 ? handleCloseDetails : undefined}
                onClose={() => { setSelectedActor(null); setSelectedDetailsMedia(null); }}
                onSelectMedia={(clickedMedia) => {
                  handleOpenMediaDetails(clickedMedia);
                }}
                tmdbApiKey={settings.tmdbApiKey}
                profilePath={selectedActor.profilePath}
              />
            )
          ) : selectedDetailsMedia ? (
            !features.onlineStream.enabled ? (
              <UnderConstructionPage
                featureName="Online Stream"
                message={features.onlineStream.maintenanceMessage}
                onBackHome={handleCloseDetails}
              />
            ) : (
              <OnlineDetailsPage
                video={selectedDetailsMedia}
                key={selectedDetailsMedia.id}
                onBack={detailsHistory.length > 1 ? handleCloseDetails : undefined}
                onClose={() => { setSelectedActor(null); setSelectedDetailsMedia(null); }}
                onPlay={(selectedVideo, season, episode) => {
                  const match = videos.find(v => {
                    if (selectedVideo.type === 'online_movie') {
                      return v.id === selectedVideo.id;
                    } else {
                      return v.id === selectedVideo.id && v.season === season && v.episode === episode;
                    }
                  });
                  const toPlay: VideoItem = {
                    ...selectedVideo,
                    sourceType: 'online',
                    season,
                    episode,
                    currentTime: match ? (match.currentTime || 0) : 0
                  };
                  handlePlayVideo(toPlay);
                }}
                onSelectMedia={handleOpenMediaDetails}
                onSelectActor={handleOpenActorDetails}
                tmdbApiKey={settings.tmdbApiKey}
                videos={videos}
                setVideos={setVideos}
                addToast={addToast}
              />
            )
          ) : (
            <>
              {activeTab === 'home' && (
                <HomePage
                  isProcessing={isProcessing}
                  videos={videos}
                  isDragActive={isDragActive}
                  handleDrag={handleDrag}
                  handleDrop={handleDrop}
                  handleSelectLocalFile={handleSelectLocalFile}
                  handleSelectDirectory={handleSelectDirectory}
                  fileInputRef={fileInputRef}
                  handleFileSelect={handleFileSelect}
                  historyVideoInputRef={historyVideoInputRef}
                  handleHistoryVideoSelect={handleHistoryVideoSelect}
                  videoUrl={videoUrl}
                  setVideoUrl={setVideoUrl}
                  onCollections={collections.browse}
                  handleUrlSubmit={handleUrlSubmit}
                  handlePlayVideo={handlePlayVideo}
                  isInstantlyPlayable={isInstantlyPlayable}
                  parseDurationToSeconds={parseDurationToSeconds}
                  formatTime={formatTime}
                  theme={settings.theme}
                  storageMode={settings.storageMode}
                  onToggleStorageMode={(mode) => {
                    const newMode: 'file' | 'localstorage' = mode === 'server' ? 'file' : 'localstorage';
                    const updated = { ...settings, storageMode: newMode };
                    setSettings(updated);
                    saveSettingsToStorage(updated);
                  }}
                  userId={settings.userId}
                />
              )}

              {activeTab === 'history' && (
                <HistoryPage
                  videos={videos}
                  historyViewMode={historyViewMode}
                  setHistoryViewMode={setHistoryViewMode}
                  settings={settings}
                  handlePlayVideo={handlePlayVideo}
                  handleRemoveVideo={handleRemoveVideo}
                  onRateVideo={handleRateVideo}
                  syncVideoToTraktHistory={syncVideoToTraktHistory}
                  isInstantlyPlayable={isInstantlyPlayable}
                  parseDurationToSeconds={parseDurationToSeconds}
                  formatTime={formatTime}
                />
              )}

              {activeTab === 'library' && (
                <LibraryPage
                  videos={videos}
                  onPlayVideo={handlePlayVideo}
                  isInstantlyPlayable={isInstantlyPlayable}
                  onNavigateToSelectMedia={() => setActiveTab('home')}
                  onRemoveVideo={handleRemoveVideo}
                  addToast={addToast}
                  setVideos={setVideos}
                  onSelectMedia={handleOpenMediaDetails}
                  tmdbApiKey={settings.tmdbApiKey}
                  playlist={playlist}
                  allPlaylists={allPlaylists}
                  onSwitchPlaylist={async (id) => {
                    await switchPlaylist(id);
                    await playIndex(0);
                  }}
                  onDeletePlaylist={deletePlaylist}
                  onCreatePlaylist={createNewPlaylist}
                  onPlayIndex={playIndex}
                />
              )}

              {activeTab === 'settings' && (
                <SettingsPage
                  settingsTab={settingsTab}
                  setSettingsTab={setSettingsTab}
                  uiOverlaySection={uiOverlaySection}
                  setUiOverlaySection={setUiOverlaySection}
                  settings={settings}
                  setSettings={setSettings}
                  handleDefaultLangChange={handleDefaultLangChange}
                  saveSettingsToStorage={saveSettingsToStorage}
                  listeningKeyFor={listeningKeyFor}
                  setListeningKeyFor={setListeningKeyFor}
                  hoveredHotkey={hoveredHotkey}
                  setHoveredHotkey={setHoveredHotkey}
                  availableProfiles={availableProfiles}
                  handleSwitchProfile={handleSwitchProfile}
                  openAuthModal={openAuthModal}
                  setDeleteTargetProfile={setDeleteTargetProfile}
                  setIsDeleteModalOpen={setIsDeleteModalOpen}
                  setRemoveError={setRemoveError}
                  setIsRemoveModalOpen={setIsRemoveModalOpen}
                  setRemoveTargetProfile={setRemoveTargetProfile}
                  setNewProfileName={setNewProfileName}
                  setNewProfilePassword={setNewProfilePassword}
                  setCreateProfileError={setCreateProfileError}
                  setIsCreateProfileModalOpen={setIsCreateProfileModalOpen}
                  addToast={addToast}
                  videos={videos}
                  setVideos={setVideos}
                  previewExpanded={previewExpanded}
                  setPreviewExpanded={setPreviewExpanded}
                  renderMockPreviewButton={renderMockPreviewButton}
                  setShowResetConfirm={setShowResetConfirm}
                />
              )}

              {activeTab === 'companion' && (
                  <NotFoundPage
                    requestedRoute="companion"
                    onBackHome={() => setActiveTab('home')}
                    onNavigate={(t) => setActiveTab(t)}
                  />
              )}

              {activeTab === 'under-construction' && (
                <UnderConstructionPage
                  onBackHome={() => setActiveTab('home')}
                />
              )}

              {(!['home', 'history', 'calendar', 'library', 'online', 'settings', 'companion', 'under-construction'].includes(activeTab) || activeTab === 'not-found') && (
                <NotFoundPage
                  requestedRoute={activeTab}
                  onBackHome={() => setActiveTab('home')}
                  onNavigate={(t) => setActiveTab(t)}
                />
              )}
            </>
          )}
        </main>
        </Following>
      </div>

      {/* Mobile Bottom Navigation */}
      <MobileBottomNav
        activeTab={activeTab}
        setActiveTab={setActiveTab}
        setSelectedActor={setSelectedActor}
        setSelectedDetailsMedia={setSelectedDetailsMedia}
      />

      {/* Fullscreen Stream Loading Transition Overlay */}
      <StreamLoadingOverlay
        isOpen={isProcessing}
        step={processingStep}
        url={processingUrl}
        title={processingTitle}
        onCancel={() => {
          setIsProcessing(false);
          setProcessingStep('');
          setProcessingUrl('');
          setProcessingTitle('');
        }}
      />

      {/* Reset settings confirmation modal */}
      {showResetConfirm && (
        <div 
          className="modal-backdrop-clean animate-fade-in" 
          onClick={() => setShowResetConfirm(false)}
          style={{
            position: 'fixed',
            inset: 0,
            background: 'rgba(0,0,0,0.85)',
            zIndex: 9999,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center'
          }}
        >
          <div 
            className="confirm-modal-box animate-scale-in" 
            onClick={(e) => e.stopPropagation()}
            style={{
              background: '#181818',
              border: '1px solid rgba(255,255,255,0.15)',
              borderRadius: '12px',
              padding: '2rem',
              width: '380px',
              textAlign: 'center',
              boxShadow: '0 20px 40px rgba(0,0,0,0.6)'
            }}
          >
            <h3 style={{ margin: '0 0 1rem 0', color: '#fff', fontSize: '1.25rem', fontFamily: 'sans-serif' }}>Reset All Settings?</h3>
            <p style={{ margin: '0 0 1.5rem 0', color: '#aaa', fontSize: '0.9rem', lineHeight: '1.5', fontFamily: 'sans-serif' }}>
              This will reset all player controls, keybinds, and display settings to their factory defaults. This action cannot be undone.
            </p>
            <div style={{ display: 'flex', justifyContent: 'center', gap: '1rem' }}>
              <button
                onClick={() => setShowResetConfirm(false)}
                style={{
                  background: 'rgba(255,255,255,0.06)',
                  border: '1px solid rgba(255,255,255,0.1)',
                  borderRadius: '6px',
                  color: 'rgba(255,255,255,0.8)',
                  padding: '0.6rem 1.5rem',
                  fontSize: '0.9rem',
                  fontWeight: 600,
                  cursor: 'pointer',
                  transition: 'background 0.2s'
                }}
                onMouseEnter={(e) => e.currentTarget.style.background = 'rgba(255,255,255,0.1)'}
                onMouseLeave={(e) => e.currentTarget.style.background = 'rgba(255,255,255,0.06)'}
              >
                Cancel
              </button>
              <button
                onClick={() => {
                  handleResetSettings();
                  setShowResetConfirm(false);
                }}
                style={{
                  background: '#e50914',
                  border: 'none',
                  borderRadius: '6px',
                  color: '#fff',
                  padding: '0.6rem 1.5rem',
                  fontSize: '0.9rem',
                  fontWeight: 600,
                  cursor: 'pointer',
                  boxShadow: '0 4px 12px rgba(229,9,20,0.3)',
                  transition: 'background 0.2s, transform 0.1s'
                }}
                onMouseEnter={(e) => e.currentTarget.style.background = '#f40b17'}
                onMouseLeave={(e) => e.currentTarget.style.background = '#e50914'}
              >
                Yes, Reset
              </button>
            </div>
          </div>
        </div>
      )}

      

      {/* Playlist slide-in panel */}
      <PlaylistPanel
        playlist={playlist}
        allPlaylists={allPlaylists}
        isOpen={showPlaylistPanel}
        isPermissionExpired={isFilesAccessExpired}
        onContinueWhereLeftOff={() => handleContinueWhereLeftOff()}
        onClose={() => setShowPlaylistPanel(false)}
        onPlayIndex={(i) => playIndex(i)}
        onRemoveItem={(fp) => {
          removePlaylistItem(fp, -1);
        }}
        onClearAll={() => {
          clearPlaylist();
        }}
        onReorder={(from, to) => {
          reorderPlaylistItem(from, to);
        }}
        onSetRepeat={(r) => setPlaylist(prev => ({ ...prev, repeat: r }))}
        onSetShuffle={(s) => setPlaylist(prev => ({ ...prev, shuffle: s }))}
        onSwitchPlaylist={async (id) => {
          const ok = await switchPlaylist(id);
          if (ok) addToast('Switched playlist', 'success');
        }}
        onRenamePlaylist={(newName, id) => {
          renamePlaylist(newName, id);
        }}
        onDeletePlaylist={(id) => {
          deletePlaylist(id);
          addToast('Deleted playlist', 'warning');
        }}
        onCreatePlaylist={(name) => {
          createNewPlaylist(name);
          addToast('Created new playlist', 'success');
        }}
        onLocateFile={handleLocateFile}
        formatTime={formatTime}
      />

      {/* Global Toast Container */}
      <div style={{
        position: 'fixed',
        bottom: '24px',
        right: '24px',
        zIndex: 9999,
        display: 'flex',
        flexDirection: 'column',
        gap: '12px',
        pointerEvents: 'none'
      }}>
        {toasts.map(t => {
          const isSuccess = t.type === 'success';
          const isError = t.type === 'error';
          const isWarning = t.type === 'warning';
          
          const iconColor = isSuccess ? '#10b981' : isError ? '#ef4444' : '#f59e0b';
          const borderHighlight = isSuccess ? 'rgba(16, 185, 129, 0.25)' : isError ? 'rgba(239, 68, 68, 0.25)' : 'rgba(245, 158, 11, 0.25)';
          const glowShadow = isSuccess ? '0 10px 25px rgba(16, 185, 129, 0.12)' : isError ? '0 10px 25px rgba(239, 68, 68, 0.12)' : '0 10px 25px rgba(245, 158, 11, 0.12)';

          return (
            <div
              key={t.id}
              style={{
                pointerEvents: 'auto',
                background: '#161616',
                border: `1px solid ${borderHighlight}`,
                color: '#fff',
                borderRadius: '10px',
                boxShadow: `0 15px 35px rgba(0, 0, 0, 0.6), ${glowShadow}`,
                display: 'flex',
                flexDirection: 'column',
                width: '350px',
                animation: 'slideIn 0.35s cubic-bezier(0.16, 1, 0.3, 1) forwards',
                position: 'relative',
                overflow: 'hidden',
                fontFamily: 'Outfit, sans-serif'
              }}
            >
              {/* Header Row */}
              <div style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                padding: '16px 18px 6px 18px'
              }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
                  {/* Icon */}
                  {isSuccess && (
                    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke={iconColor} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" style={{ flexShrink: 0 }}>
                      <path d="M22 11.08V12a10 10 0 1 1-5.93-9.14" />
                      <polyline points="22 4 12 14.01 9 11.01" />
                    </svg>
                  )}
                  {isError && (
                    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke={iconColor} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" style={{ flexShrink: 0 }}>
                      <circle cx="12" cy="12" r="10" />
                      <line x1="12" y1="8" x2="12" y2="12" />
                      <line x1="12" y1="16" x2="12.01" y2="16" />
                    </svg>
                  )}
                  {isWarning && (
                    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke={iconColor} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" style={{ flexShrink: 0 }}>
                      <path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" />
                      <line x1="12" y1="9" x2="12" y2="13" />
                      <line x1="12" y1="17" x2="12.01" y2="17" />
                    </svg>
                  )}
                  <span style={{ fontSize: '0.92rem', fontWeight: 700, color: '#ffffff' }}>{t.title}</span>
                </div>
                <button
                  type="button"
                  onClick={() => setToasts(prev => prev.filter(item => item.id !== t.id))}
                  style={{
                    background: 'none',
                    border: 'none',
                    color: 'rgba(255, 255, 255, 0.4)',
                    cursor: 'pointer',
                    fontSize: '1.2rem',
                    padding: 0,
                    lineHeight: 1,
                    transition: 'color 0.15s'
                  }}
                  onMouseEnter={e => e.currentTarget.style.color = '#ffffff'}
                  onMouseLeave={e => e.currentTarget.style.color = 'rgba(255, 255, 255, 0.4)'}
                >
                  ×
                </button>
              </div>

              {/* Subtitle text and optional Action */}
              <div style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '12px',
                padding: '0 18px 12px 46px'
              }}>
                <span style={{ fontSize: '0.82rem', color: 'rgba(255, 255, 255, 0.75)', lineHeight: 1.4 }}>{t.text}</span>
                {(t as any).onAction && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      (t as any).onAction();
                      setToasts(prev => prev.filter(item => item.id !== t.id));
                    }}
                    style={{
                      background: 'var(--surface-3, #232b36)',
                      border: '1px solid var(--control-border, #6c778a)',
                      color: 'var(--text-1, #ffffff)',
                      borderRadius: '6px',
                      padding: '4px 10px',
                      fontSize: '0.75rem',
                      fontWeight: 700,
                      cursor: 'pointer',
                      flexShrink: 0
                    }}
                  >
                    {(t as any).actionLabel || 'Undo'}
                  </button>
                )}
              </div>

              {/* Bottom countdown strip */}
              <div 
                onClick={() => {
                  setToasts(prev => prev.map(item => {
                    if (item.id === t.id) {
                      return { ...item, isPaused: !item.isPaused };
                    }
                    return item;
                  }));
                }}
                style={{
                  background: 'rgba(0, 0, 0, 0.25)',
                  borderTop: '1px solid rgba(255, 255, 255, 0.04)',
                  padding: '8px 18px',
                  fontSize: '0.72rem',
                  color: 'rgba(255, 255, 255, 0.45)',
                  textAlign: 'left',
                  cursor: 'pointer',
                  userSelect: 'none'
                }}
              >
                {t.isPaused 
                  ? "Auto-dismiss paused. Click to resume." 
                  : `This message will close in ${Math.ceil(t.timeLeft / 1000)} seconds. Click to stop.`}
              </div>

              {/* Bottom Progress Bar */}
              <div style={{
                position: 'absolute',
                bottom: 0,
                left: 0,
                height: '2.5px',
                background: iconColor,
                width: `${(t.timeLeft / t.duration) * 100}%`,
                transition: 'width 0.1s linear'
              }} />
            </div>
          );
        })}
      </div>

      {/* Modal 1: "Log in or create account" */}
      <AuthModal
        isOpen={isAuthModalOpen}
        initialTab={authModalTab}
        onClose={() => {
          setIsAuthModalOpen(false);
          setSelectedProfileForLogin(null);
        }}
        selectedProfileForLogin={selectedProfileForLogin}
        onAuthSuccess={onAuthSuccess ? (uid, uname) => {
          if (onAuthSuccess) onAuthSuccess(uid);
        } : undefined}
        initiateTraktPkceAuth={initiateTraktPkceAuth}
        settings={settings}
        setSettings={setSettings}
        saveSettingsToStorage={saveSettingsToStorage}
        videos={videos}
        setVideos={setVideos}
        addToast={addToast}
        fetchProfiles={fetchProfiles}
        defaultSettings={defaultSettings}
      />

      {/* Modal 2: "Create Account" (account type picker) */}
      <CreateAccountModal
        isOpen={isCreateProfileModalOpen}
        onClose={() => setIsCreateProfileModalOpen(false)}
        settings={settings}
        setSettings={setSettings}
        saveSettingsToStorage={saveSettingsToStorage}
        videos={videos}
        setVideos={setVideos}
        addToast={addToast}
        fetchProfiles={fetchProfiles}
        defaultSettings={defaultSettings}
        onAuthSuccess={onAuthSuccess ? (uid) => {
          if (onAuthSuccess) onAuthSuccess(uid);
        } : undefined}
      />

      {/* Delete Confirmation Modal */}
      {isDeleteModalOpen && (
        <div style={{
          position: 'fixed',
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          background: 'rgba(0,0,0,0.65)',
          backdropFilter: 'blur(12px)',
          zIndex: 9990,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          animation: 'fadeIn 0.2s ease-out'
        }}>
          <div style={{
            width: '400px',
            background: '#121622',
            border: '1px solid rgba(239, 68, 68, 0.25)',
            borderRadius: '18px',
            boxShadow: '0 25px 60px rgba(0, 0, 0, 0.8), 0 0 35px rgba(239, 68, 68, 0.15)',
            overflow: 'hidden',
            padding: '26px 22px',
            display: 'flex',
            flexDirection: 'column',
            gap: '16px',
            fontFamily: 'Outfit, sans-serif',
            animation: 'scaleIn 0.3s cubic-bezier(0.34, 1.56, 0.64, 1)'
          }}>
            <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
              <span style={{ fontSize: '1.1rem', fontWeight: 700, color: '#ef4444' }}>
                ⚠️ Permanent Deletion
              </span>
              <span style={{ fontSize: '0.78rem', color: 'rgba(255,255,255,0.7)', lineHeight: 1.4 }}>
                {deleteTargetProfile?.isOnlyProfile ? (
                  <>
                    Are you sure you want to delete profile <strong>{deleteTargetProfile?.name}</strong>? Because this is the only profile on your cloud account, <strong>deleting this profile will permanently delete your account and all associated data</strong>.
                  </>
                ) : (
                  <>
                    Are you sure you want to permanently delete profile <strong>{deleteTargetProfile?.name}</strong>? All associated watch history, bookmarks, and settings will be permanently destroyed.
                  </>
                )}
              </span>
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
              <label style={{ fontSize: '0.72rem', color: 'rgba(255,255,255,0.4)', fontWeight: 600 }}>
                Type <strong style={{ color: '#ef4444' }}>DELETE</strong> to confirm:
              </label>
              <input
                type="text"
                placeholder="Type DELETE..."
                value={deleteConfirmText}
                onChange={e => setDeleteConfirmText(e.target.value)}
                style={{
                  background: 'rgba(0,0,0,0.3)',
                  border: '1px solid rgba(255,255,255,0.12)',
                  borderRadius: '6px',
                  padding: '8px 12px',
                  fontSize: '0.78rem',
                  color: '#fff',
                  outline: 'none'
                }}
              />
            </div>

            <div style={{ display: 'flex', gap: '10px', marginTop: '8px' }}>
              <button
                type="button"
                disabled={deleteConfirmText !== 'DELETE'}
                onClick={async () => {
                  if (deleteConfirmText !== 'DELETE' || !deleteTargetProfile) return;
                  const isLocalTarget = deleteTargetProfile.userId === 'local' || deleteTargetProfile.userId.startsWith('local_');
                  
                  if (isLocalTarget) {
                    try {
                      let localProfiles = [];
                      try {
                        const localSaved = localStorage.getItem('valor_local_profiles');
                        if (localSaved) localProfiles = JSON.parse(localSaved);
                      } catch {}
                      
                      localProfiles = localProfiles.filter((p: any) => p.userId !== deleteTargetProfile.userId);
                      localStorage.setItem('valor_local_profiles', JSON.stringify(localProfiles));
                      
                      const settingsKey = deleteTargetProfile.userId === 'local' ? 'valor_settings' : `valor_settings_${deleteTargetProfile.userId}`;
                      const videosKey = deleteTargetProfile.userId === 'local' ? 'valor_videos' : `valor_videos_${deleteTargetProfile.userId}`;
                      localStorage.removeItem(settingsKey);
                      localStorage.removeItem(videosKey);
                      
                      addToast(`Successfully deleted local profile: ${deleteTargetProfile.name}`, 'success');
                      
                      if (settings.userId === deleteTargetProfile.userId) {
                        const serverProfiles = availableProfiles.filter((p: any) => p.userId !== 'local' && !p.userId.startsWith('local_') && p.userId !== deleteTargetProfile.userId);
                        const combinedRemaining = [...localProfiles, ...serverProfiles];
                        
                        if (combinedRemaining.length > 0) {
                          const nextProfile = combinedRemaining[0];
                          localStorage.setItem('valor_active_user_id', nextProfile.userId);
                          
                          const nextIsLocal = nextProfile.userId === 'local' || nextProfile.userId.startsWith('local_');
                          if (nextIsLocal) {
                            const nextSettingsKey = nextProfile.userId === 'local' ? 'valor_settings' : `valor_settings_${nextProfile.userId}`;
                            const nextVideosKey = nextProfile.userId === 'local' ? 'valor_videos' : `valor_videos_${nextProfile.userId}`;
                            const saved = localStorage.getItem(nextSettingsKey);
                            if (saved) {
                              try { setSettings({ ...defaultSettings, ...JSON.parse(saved), userId: nextProfile.userId, storageMode: 'localstorage' }); } catch {}
                            } else {
                              setSettings({ ...defaultSettings, userId: nextProfile.userId, storageMode: 'localstorage', profileName: nextProfile.name });
                            }
                            const savedVids = localStorage.getItem(nextVideosKey);
                            if (savedVids) {
                              try { setVideos(JSON.parse(savedVids)); } catch {}
                            } else {
                              setVideos([]);
                            }
                          } else {
                            setSettings({
                              ...defaultSettings,
                              userId: nextProfile.userId,
                              storageMode: 'file'
                            });
                            
                            try {
                              const pData = await gqlFetch(`
                                query GetProfileData($userId: String!) {
                                  profile(userId: $userId) {
                                    settings
                                    history
                                  }
                                }
                              `, { userId: nextProfile.userId });
                              const profileData = pData.profile || {};
                              if (profileData && profileData.settings) {
                                setSettings({
                                  ...defaultSettings,
                                  ...profileData.settings,
                                  userId: nextProfile.userId,
                                  storageMode: 'file'
                                });
                              }
                              if (profileData && Array.isArray(profileData.history)) {
                                setVideos(profileData.history.map((v: any) => ({
                                  ...v,
                                  audioTracks: v.audioTracks || [],
                                  subtitleTracks: v.subtitleTracks || []
                                })));
                              }
                            } catch {}
                          }
                        } else {
                          localStorage.removeItem('valor_active_user_id');
                          setSettings({
                            ...defaultSettings,
                            userId: 'local',
                            storageMode: 'localstorage',
                            isOnboarded: false
                          });
                          setVideos([]);
                        }
                      }
                      
                      setIsDeleteModalOpen(false);
                      setDeleteTargetProfile(null);
                      setDeleteConfirmText('');
                      await fetchProfiles();
                    } catch (e: any) {
                      addToast(e.message || 'Deletion error', 'error');
                    }
                  } else {
                    try {
                      const res = await secureFetch(`${BACKEND_ORIGIN}/api/profile/delete`, {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify({ userId: deleteTargetProfile.userId })
                      });
                      const resData = await res.json();
                      if (resData.success) {
                        if (resData.accountDeleted) {
                          try {
                            await fetch('/auth/logout', { method: 'POST', credentials: 'include' });
                          } catch {}
                          localStorage.removeItem('valor_logged_in_username');
                          const localUserId = 'local_' + Math.random().toString(36).substring(2, 11);
                          localStorage.setItem('valor_active_user_id', localUserId);
                          const freshSettings = {
                            ...defaultSettings,
                            userId: localUserId,
                            profileName: 'Local Profile',
                            storageMode: 'localstorage' as const,
                            experienceMode: 'local' as const,
                            isOnboarded: true
                          };
                          try {
                            localStorage.setItem(`valor_settings_${localUserId}`, JSON.stringify(freshSettings));
                            localStorage.setItem('valor_settings', JSON.stringify(freshSettings));
                          } catch {}
                          setSettings(freshSettings);
                          setVideos([]);
                          addToast(`Permanently deleted profile and cloud account: ${deleteTargetProfile.name}`, 'success');
                        } else {
                          addToast(`Successfully deleted profile: ${deleteTargetProfile.name}`, 'success');
                          
                          if (settings.userId === deleteTargetProfile.userId) {
                            const rem = resData.remainingProfiles || [];
                            if (rem.length > 0) {
                              const nextP = rem[0];
                              localStorage.setItem('valor_active_user_id', nextP.userId);
                              setSettings(prev => ({
                                ...prev,
                                userId: nextP.userId,
                                profileName: nextP.name || prev.profileName,
                                storageMode: 'file' as const
                              }));
                            } else {
                              const localUserId = 'local_' + Math.random().toString(36).substring(2, 11);
                              localStorage.setItem('valor_active_user_id', localUserId);
                              setSettings(prev => ({
                                ...prev,
                                userId: localUserId,
                                profileName: 'Local Profile',
                                storageMode: 'localstorage' as const,
                                experienceMode: 'local' as const
                              }));
                            }
                          }
                        }
                        
                        setIsDeleteModalOpen(false);
                        setDeleteTargetProfile(null);
                        setDeleteConfirmText('');
                        await fetchProfiles();
                      } else {
                        addToast(resData.error || 'Deletion failed', 'error');
                      }
                    } catch (e: any) {
                      addToast(e.message || 'Deletion error', 'error');
                    }
                  }
                }}
                style={{
                  flex: 1,
                  background: deleteConfirmText === 'DELETE' ? '#ef4444' : 'rgba(239,68,68,0.2)',
                  border: 'none',
                  color: deleteConfirmText === 'DELETE' ? '#ffffff' : 'rgba(255,255,255,0.2)',
                  padding: '10px 16px',
                  fontSize: '0.8rem',
                  borderRadius: '6px',
                  cursor: deleteConfirmText === 'DELETE' ? 'pointer' : 'not-allowed',
                  fontWeight: 600,
                  transition: 'background-color 0.2s'
                }}
              >
                Delete Profile
              </button>
              <button
                type="button"
                onClick={() => {
                  setIsDeleteModalOpen(false);
                  setDeleteTargetProfile(null);
                  setDeleteConfirmText('');
                }}
                style={{
                  background: 'rgba(255,255,255,0.08)',
                  border: 'none',
                  color: '#fff',
                  padding: '10px 16px',
                  fontSize: '0.8rem',
                  borderRadius: '6px',
                  cursor: 'pointer',
                  fontWeight: 600
                }}
              >
                Cancel
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Remove Confirmation Modal (Hides from switcher view on this device with verification) */}
      {isRemoveModalOpen && (
        <div style={{
          position: 'fixed',
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          background: 'rgba(0,0,0,0.65)',
          backdropFilter: 'blur(12px)',
          zIndex: 9990,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          animation: 'fadeIn 0.2s ease-out'
        }}>
          <div style={{
            width: '400px',
            background: '#121622',
            border: '1px solid rgba(255, 255, 255, 0.08)',
            borderRadius: '18px',
            boxShadow: '0 25px 60px rgba(0, 0, 0, 0.8), 0 0 35px rgba(99, 102, 241, 0.15)',
            overflow: 'hidden',
            padding: '26px 22px',
            display: 'flex',
            flexDirection: 'column',
            gap: '16px',
            fontFamily: 'Outfit, sans-serif',
            animation: 'scaleIn 0.3s cubic-bezier(0.34, 1.56, 0.64, 1)'
          }}>
            <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
              <span style={{ fontSize: '1.1rem', fontWeight: 700, color: '#ffffff' }}>
                Remove Profile from Switcher
              </span>
              <span style={{ fontSize: '0.78rem', color: 'rgba(255,255,255,0.7)', lineHeight: 1.4 }}>
                This will remove the profile <strong>{removeTargetProfile?.name}</strong> from this device's profile list. The profile data is NOT deleted and remains safe on the server.
              </span>
            </div>

            {removeTargetProfile?.hasPassword ? (
              <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
                <label style={{ fontSize: '0.72rem', color: 'rgba(255,255,255,0.4)', fontWeight: 600 }}>
                  Enter Password to Verify:
                </label>
                <input
                  type="password"
                  placeholder="Enter password..."
                  value={removePasswordText}
                  onChange={e => setRemovePasswordText(e.target.value)}
                  style={{
                    background: 'rgba(0,0,0,0.3)',
                    border: '1px solid rgba(255,255,255,0.12)',
                    borderRadius: '6px',
                    padding: '8px 12px',
                    fontSize: '0.78rem',
                    color: '#fff',
                    outline: 'none'
                  }}
                  onKeyDown={e => {
                    if (e.key === 'Enter') {
                      document.getElementById('remove-confirm-btn')?.click();
                    }
                  }}
                />
              </div>
            ) : (
              <span style={{ fontSize: '0.72rem', color: '#2ecc71', fontWeight: 500 }}>
                ✓ No password required for this profile.
              </span>
            )}

            {removeError && (
              <div style={{ fontSize: '0.75rem', color: '#ef4444' }}>
                ⚠️ {removeError}
              </div>
            )}

            <div style={{ display: 'flex', gap: '10px', marginTop: '8px' }}>
              <button
                id="remove-confirm-btn"
                type="button"
                onClick={async () => {
                  if (!removeTargetProfile) return;
                  setRemoveError('');
                  
                  if (removeTargetProfile.userId === 'local' || removeTargetProfile.userId.startsWith('local_')) {
                    let localProfiles = [];
                    try {
                      const localSaved = localStorage.getItem('valor_local_profiles');
                      if (localSaved) {
                        localProfiles = JSON.parse(localSaved);
                      }
                    } catch {}
                    
                    localProfiles = localProfiles.filter((p: any) => p.userId !== removeTargetProfile.userId);
                    localStorage.setItem('valor_local_profiles', JSON.stringify(localProfiles));
                    
                    localStorage.removeItem(`valor_settings_${removeTargetProfile.userId}`);
                    localStorage.removeItem(`valor_videos_${removeTargetProfile.userId}`);
                    
                    addToast(`Deleted local profile: ${removeTargetProfile.name}`, 'success');
                    
                    if (settings.userId === removeTargetProfile.userId) {
                      const nextProfile = localProfiles[0] || { userId: 'local', storageMode: 'localstorage' };
                      localStorage.setItem('valor_active_user_id', nextProfile.userId);
                      
                      const settingsKey = nextProfile.userId === 'local' ? 'valor_settings' : `valor_settings_${nextProfile.userId}`;
                      const videosKey = nextProfile.userId === 'local' ? 'valor_videos' : `valor_videos_${nextProfile.userId}`;
                      
                      const saved = localStorage.getItem(settingsKey);
                      if (saved) {
                        setSettings({ ...defaultSettings, ...JSON.parse(saved), userId: nextProfile.userId, storageMode: 'localstorage' });
                      } else {
                        setSettings({ ...defaultSettings, userId: nextProfile.userId, storageMode: 'localstorage' });
                      }
                      const savedVideos = localStorage.getItem(videosKey);
                      if (savedVideos) {
                        setVideos(JSON.parse(savedVideos));
                      } else {
                        setVideos([]);
                      }
                    }
                    
                    setIsRemoveModalOpen(false);
                    setRemoveTargetProfile(null);
                    setRemovePasswordText('');
                    setRemoveError('');
                    await fetchProfiles();
                    return;
                  }
                  
                  if (removeTargetProfile.hasPassword) {
                    try {
                      const res = await secureFetch(`${BACKEND_ORIGIN}/api/profile/login`, {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify({ userId: removeTargetProfile.userId, password: removePasswordText })
                      });
                      const resData = await res.json();
                      if (!resData.success) {
                        setRemoveError('Incorrect password. Access denied.');
                        return;
                      }
                    } catch (e: any) {
                      setRemoveError(e.message || 'Verification failed');
                      return;
                    }
                  }

                  const newHidden = [...hiddenProfileIds, removeTargetProfile.userId];
                  setHiddenProfileIds(newHidden);
                  localStorage.setItem('valor_hidden_profile_ids', JSON.stringify(newHidden));
                  
                  addToast(`Removed profile: ${removeTargetProfile.name} from switcher list`, 'success');
                  
                  setIsRemoveModalOpen(false);
                  setRemoveTargetProfile(null);
                  setRemovePasswordText('');
                  setRemoveError('');
                }}
                style={{
                  flex: 1,
                  background: '#ef4444',
                  border: 'none',
                  color: '#ffffff',
                  padding: '10px 16px',
                  fontSize: '0.8rem',
                  borderRadius: '6px',
                  cursor: 'pointer',
                  fontWeight: 600
                }}
              >
                Remove Profile
              </button>
              <button
                type="button"
                onClick={() => {
                  setIsRemoveModalOpen(false);
                  setRemoveTargetProfile(null);
                  setRemovePasswordText('');
                  setRemoveError('');
                }}
                style={{
                  background: 'rgba(255,255,255,0.08)',
                  border: 'none',
                  color: '#fff',
                  padding: '10px 16px',
                  fontSize: '0.8rem',
                  borderRadius: '6px',
                  cursor: 'pointer',
                  fontWeight: 600
                }}
              >
                Cancel
              </button>
            </div>
          </div>
        </div>
      )}
      {/* Trakt Rewatch Confirmation Modal */}
      {isRewatchModalOpen && (
        <div style={{
          position: 'fixed',
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          background: 'rgba(0,0,0,0.65)',
          backdropFilter: 'blur(12px)',
          zIndex: 9990,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          animation: 'fadeIn 0.2s ease-out'
        }}>
          <div style={{
            width: '420px',
            background: 'rgba(22,22,22,0.95)',
            border: '1px solid rgba(255,255,255,0.1)',
            borderRadius: '12px',
            boxShadow: '0 25px 50px -12px rgba(0,0,0,0.7)',
            overflow: 'hidden',
            padding: '24px',
            display: 'flex',
            flexDirection: 'column',
            gap: '16px',
            position: 'relative',
            animation: 'scaleIn 0.3s cubic-bezier(0.34, 1.56, 0.64, 1)'
          }}>
            {/* Close Button X at Top Right */}
            <button
              onClick={() => {
                setIsRewatchModalOpen(false);
                setRewatchVideoTarget(null);
              }}
              style={{
                position: 'absolute',
                top: '16px',
                right: '16px',
                background: 'rgba(255,255,255,0.05)',
                border: 'none',
                color: '#fff',
                cursor: 'pointer',
                borderRadius: '50%',
                width: '28px',
                height: '28px',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                transition: 'background 0.2s'
              }}
              onMouseEnter={(e) => e.currentTarget.style.background = 'rgba(255,255,255,0.15)'}
              onMouseLeave={(e) => e.currentTarget.style.background = 'rgba(255,255,255,0.05)'}
            >
              <X size={14} />
            </button>

            <div style={{ display: 'flex', flexDirection: 'column', gap: '6px', paddingRight: '24px' }}>
              <span style={{ fontSize: '1.1rem', fontWeight: 700, color: '#ff7a00' }}>
                Sync Another Watch?
              </span>
              <span style={{ fontSize: '0.85rem', color: 'rgba(255,255,255,0.85)', fontWeight: 600 }}>
                {rewatchVideoTarget?.title}
              </span>
              <span style={{ fontSize: '0.78rem', color: 'rgba(255,255,255,0.65)', lineHeight: 1.4, marginTop: '8px' }}>
                You have already synced this media to your Trakt.tv watch history. Did you rewatch this media and want to push another watch history record?
              </span>
            </div>

            <div style={{ display: 'flex', gap: '12px', marginTop: '8px' }}>
              <button
                type="button"
                onClick={() => {
                  if (rewatchVideoTarget) {
                    syncVideoToTraktHistory(rewatchVideoTarget, undefined, true);
                  }
                  setIsRewatchModalOpen(false);
                  setRewatchVideoTarget(null);
                }}
                style={{
                  flex: 1,
                  background: '#ff7a00',
                  border: 'none',
                  color: '#ffffff',
                  padding: '10px 16px',
                  fontSize: '0.85rem',
                  borderRadius: '6px',
                  cursor: 'pointer',
                  fontWeight: 600,
                  transition: 'background-color 0.2s'
                }}
              >
                Submit
              </button>
              <button
                type="button"
                onClick={() => {
                  setIsRewatchModalOpen(false);
                  setRewatchVideoTarget(null);
                }}
                style={{
                  background: 'rgba(255,255,255,0.08)',
                  border: 'none',
                  color: '#fff',
                  padding: '10px 16px',
                  fontSize: '0.85rem',
                  borderRadius: '6px',
                  cursor: 'pointer',
                  fontWeight: 600
                }}
              >
                Cancel
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Local Player Reload Guard Modal */}
      <ReloadGuardModal
        isOpen={showReloadModal}
        onStay={handleDismissReloadModal}
        onReloadAnyway={handleReloadAnyway}
      />
    </div>
  );
}

export default function AppWithErrorBoundary() {
  const [currentPath, setCurrentPath] = useState(() => window.location.pathname + window.location.hash);

  useEffect(() => {
    const handleRoute = () => {
      setCurrentPath(window.location.pathname + window.location.hash);
    };
    window.addEventListener('popstate', handleRoute);
    window.addEventListener('hashchange', handleRoute);
    return () => {
      window.removeEventListener('popstate', handleRoute);
      window.removeEventListener('hashchange', handleRoute);
    };
  }, []);

  const isEmbedRoute =
    currentPath.startsWith('/embed') ||
    window.location.hash.startsWith('#/embed') ||
    new URLSearchParams(window.location.search).get('embed') === '1';

  if (isEmbedRoute) {
    return (
      <ErrorBoundary>
        <PlatformNotices><EmbedPlayerPage /></PlatformNotices>
      </ErrorBoundary>
    );
  }

  // Dedicated /service and /sidecar routes
  const isServiceRoute = 
    currentPath.startsWith('/service') ||
    currentPath.startsWith('/sidecar') ||
    window.location.pathname === '/service' ||
    window.location.pathname.startsWith('/service') ||
    window.location.pathname === '/sidecar' ||
    window.location.hash.startsWith('#/service');

  if (isServiceRoute) {
    return <NotFoundPage requestedRoute="service" onBackHome={() => { window.location.href = '/'; }} />;
  }

  // Hidden Admin Route - strictly accessed via /users/admin/usure
  const isHiddenAdminPoint = 
    window.location.pathname === '/users/admin/usure' ||
    window.location.pathname.startsWith('/users/admin/usure') ||
    window.location.hash.startsWith('#/users/admin/usure');

  if (isHiddenAdminPoint) {
    return (
      <ErrorBoundary>
        <div style={{ minHeight: '100vh', backgroundColor: 'var(--bg-color, #0b0f19)' }}>
          <Suspense fallback={<div role="status">Loading dashboard…</div>}><AdminDashboard /></Suspense>
        </div>
      </ErrorBoundary>
    );
  }

  return (
    <ErrorBoundary>
      <PlatformNotices><App /></PlatformNotices>
    </ErrorBoundary>
  );
}
