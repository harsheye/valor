import './AdminDashboard.css';
import { Brand, Button, IconButton } from '../components/admin/Controls';
import { Menu, Moon, Sun, PanelLeft, Webhook } from 'lucide-react';
import { Audience } from '../components/admin/Audience';
import React, { useState, useEffect, useCallback, useMemo } from 'react';
import { 
  Activity, 
  Users, 
  Server, 
  HardDrive, 
  Clock, 
  ArrowUpRight, 
  Shield, 
  Cpu, 
  Globe, 
  RefreshCw, 
  Zap, 
  BarChart3, 
  Layers, 
  Wifi, 
  CheckCircle2, 
  AlertCircle, 
  Trash2, 
  Monitor, 
  Smartphone, 
  Tablet, 
  Radio, 
  ExternalLink, 
  ChevronRight, 
  Filter, 
  Eye, 
  EyeOff, 
  Lock, 
  LogOut, 
  Key, 
  ArrowLeft,
  Database,
  Search,
  Check,
  X,
  ChevronDown,
  ChevronUp,
  SlidersHorizontal,
  RotateCcw,
  AlertTriangle,
  Info,
  Calendar,
  TrendingUp,
  Laptop,
  Copy,
  Play,
  Pause,
  Compass,
  Share2,
  Flame,
  Send,
  MapPin,
  Download,
  Power,
  ShieldAlert,
  Film
} from 'lucide-react';

import { VisitedDevicesTab } from '../components/admin/VisitedDevicesTab';
import { OpenSessionsTab } from '../components/admin/OpenSessionsTab';
import { WebhooksTab } from '../components/admin/WebhooksTab';
import { DeviceDetailModal } from '../components/admin/DeviceDetailModal';
import { SaaSTrendCharts } from '../components/admin/SaaSTrendCharts';
import { EmbedProvidersTab } from '../components/admin/EmbedProvidersTab';

// Real-Time Event Portal Components
import { useAdminRealtime, type RealtimeEnvelope } from '../components/admin/realtime/useAdminRealtime';
import { ConnectionStatus } from '../components/admin/realtime/ConnectionStatus';
import { EventToastContainer, type ToastItem } from '../components/admin/realtime/EventToast';
import { NotificationCenter, type AlertItem } from '../components/admin/realtime/NotificationCenter';
import { CommandPalette } from '../components/admin/realtime/CommandPalette';
import { AlertRuleEditor, type AlertRule } from '../components/admin/realtime/AlertRuleEditor';
import { BlockListManager, type BlockListItem, type AutoBlockSuggestion, type AdminSession } from '../components/admin/realtime/BlockListManager';
import { AuditLogViewer, type AuditLogEntry } from '../components/admin/realtime/AuditLogViewer';
import { SessionList, type PlaybackSession } from '../components/admin/realtime/SessionList';
import { ErrorGroups, type ErrorGroupItem } from '../components/admin/realtime/ErrorGroups';
import { PlaybackQuality } from '../components/admin/realtime/PlaybackQuality';
import { ContentInsights } from '../components/admin/realtime/ContentInsights';
import { GeoAnalytics } from '../components/admin/realtime/GeoAnalytics';
import { InfraHealth } from '../components/admin/realtime/InfraHealth';
import { MaintenanceBroadcast } from '../components/admin/realtime/MaintenanceBroadcast';
import { DataRetention } from '../components/admin/realtime/DataRetention';

import { TrafficTools } from '../components/admin/realtime/TrafficTools';
import { LiveChart } from '../components/admin/realtime/LiveChart';
import { InboundWebhookModal } from '../components/admin/realtime/InboundWebhookModal';
import { AdminDashboardSkeleton } from '../components/admin/realtime/AdminSkeletons';

interface ActiveUser {
  sessionId: string;
  deviceId?: string;
  ip: string;
  browser: string;
  os: string;
  device: string;
  userId: string;
  profileName: string;
  currentPath: string;
  durationSeconds: number;
  bytesTransferred: number;
  totalRequests: number;
  status: 'online' | 'idle' | 'streaming';
  lastSeen?: string;
  firstSeen?: string;
  country?: string;
  countryCode?: string;
  city?: string;
  region?: string;
  isp?: string;
  reverseDns?: string;
  flag?: string;
  isMyDevice?: boolean;
}

interface AdminOverview {
  activeUsersCount: number;
  activeUsers: ActiveUser[];
  totalVisitors: number;
  totalRequests: number;
  totalBytes: number;
  avgDurationSeconds: number;
  redis: {
    connected: boolean;
    cacheHits: number;
    cacheMisses: number;
    hitRatio: string;
  };
  postgres: {
    connected: boolean;
  };
}

interface ActivityItem {
  label: string;
  sublabel?: string;
  date?: string;
  hour?: string;
  requests: number;
  bytes: number;
  activeUsers: number;
  thirdPartyRequests?: number;
}

interface AvailableDateItem {
  day: string;
  count: number;
  third_party_count: number;
}

interface ThirdPartyEndpoint {
  service: string;
  path: string;
  requests: number;
  bytes: number;
  avgLatencyMs: number;
  errorCount: number;
  lastCalled?: string | null;
}

interface ThirdPartyService {
  name: string;
  service?: string;
  requests: number;
  bytes: number;
  avgLatencyMs: number;
  errorCount: number;
  lastCalled?: string | null;
  status: 'operational' | 'degraded' | 'offline';
}

interface ThirdPartyStats {
  totalRequests: number;
  totalBytes: number;
  avgLatencyMs: number;
  services: ThirdPartyService[];
  endpoints: ThirdPartyEndpoint[];
}

interface TimeframeSummary {
  timeframe: string;
  targetDate: string;
  totalRequests: number;
  totalBytes: number;
  totalVisitors: number;
  thirdPartyRequests: number;
  thirdPartyRatio: string;
  peakActivity: { label: string; requests: number };
}

interface BreakdownItem {
  name: string;
  count: number;
  percentage: number;
}

interface TimeBucket {
  label: string;
  count: number;
  range: string;
}

interface DetailedAnalytics {
  timeframe?: string;
  targetDate?: string;
  activityData?: ActivityItem[];
  hourlyData: ActivityItem[];
  timeframeSummary?: TimeframeSummary;
  availableDates?: AvailableDateItem[];
  thirdPartyStats?: ThirdPartyStats;
  browserBreakdown: BreakdownItem[];
  osBreakdown: BreakdownItem[];
  deviceBreakdown: BreakdownItem[];
  topPaths: { path: string; count: number }[];
  timeSpentBuckets: TimeBucket[];
}

interface VisitorDevice {
  deviceId: string;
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
  isMyDevice?: boolean;
}

interface VisitorDevicesResponse {
  devices: VisitorDevice[];
  totalDevicesCount: number;
  totalEmbedCallsCount: number;
  topEmbedReferrers: { referer: string; count: number; last_seen?: string }[];
}

interface TrafficLog {
  id: string;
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
  country?: string;
  countryCode?: string;
  city?: string;
  region?: string;
  isp?: string;
  reverseDns?: string;
  flag?: string;
  isMyDevice?: boolean;
}

interface Webhook {
  id: string;
  name: string;
  url: string;
  secret?: string;
  events: string[];
  enabled: boolean;
  createdAt: string;
  lastTriggered?: string | null;
  totalDeliveries: number;
  failedDeliveries: number;
}

interface WebhookDelivery {
  id: string;
  webhookId: string;
  webhookName: string;
  event: string;
  status: 'success' | 'failed';
  statusCode: number;
  latencyMs: number;
  payload: string;
  responseBody?: string;
  createdAt: string;
}

interface UserAccount {
  userId: string;
  name: string;
  username?: string;
  createdAt: string;
  storageMode: string;
  historyCount: number;
  bookmarksCount: number;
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

const ALL_METHODS = ['GET', 'POST', 'OPTIONS', 'PUT', 'DELETE', 'PATCH'] as const;

const ALL_STATUS_GROUPS = [
  { id: '2xx', label: '2xx Success', color: 'var(--success)', bg: 'rgba(34, 197, 94, 0.15)' },
  { id: '3xx', label: '3xx Redirect', color: 'var(--accent)', bg: 'rgba(59, 130, 246, 0.15)' },
  { id: '4xx', label: '4xx Client Err', color: 'var(--warning)', bg: 'rgba(245, 158, 11, 0.15)' },
  { id: '5xx', label: '5xx Server Err', color: 'var(--danger)', bg: 'rgba(239, 68, 68, 0.15)' }
] as const;

const ALL_CATEGORIES = [
  { id: '3rdparty', label: '3rd Party APIs (VLR, Trakt, TMDB)', color: '#ec4899', bg: 'rgba(236, 72, 153, 0.15)' },
  { id: 'api', label: 'Internal API (/api/*)', color: 'var(--accent)', bg: 'rgba(56, 189, 248, 0.15)' },
  { id: 'stream', label: 'Media / Stream', color: 'var(--accent)', bg: 'rgba(192, 132, 252, 0.15)' },
  { id: 'static', label: 'Static Assets', color: 'var(--text-3)', bg: 'rgba(148, 163, 184, 0.15)' },
  { id: 'other', label: 'Pages / Other', color: 'var(--warning)', bg: 'rgba(251, 191, 36, 0.15)' }
] as const;

export function isThirdPartyPath(path: string): boolean {
  if (!path) return false;
  return (
    path.startsWith('/api/vlr') ||
    path.startsWith('/api/trakt') ||
    path.startsWith('/api/tmdb') ||
    path.includes('/subtitles') ||
    path.includes('opensubtitles') ||
    path.includes('vlr.gg') ||
    path.includes('trakt.tv') ||
    path.includes('themoviedb.org')
  );
}

export function getThirdPartyService(path: string): string {
  if (!path) return 'Other';
  if (path.includes('/vlr') || path.includes('vlr.gg')) return 'VLR.gg';
  if (path.includes('/trakt') || path.includes('trakt.tv')) return 'Trakt.tv';
  if (path.includes('/tmdb') || path.includes('themoviedb.org')) return 'TMDB';
  if (path.includes('/subtitles') || path.includes('opensubtitles')) return 'OpenSubtitles';
  return '3rd Party';
}

function categorizePath(path: string): '3rdparty' | 'stream' | 'api' | 'static' | 'other' {
  if (!path) return 'other';
  if (isThirdPartyPath(path)) {
    return '3rdparty';
  }
  if (/\.(mp4|webm|m3u8|ts|m4s|mp3|ogg|wav)(\?|$)/i.test(path) || path.includes('/stream') || path.includes('/video') || path.includes('/local-video-stream')) {
    return 'stream';
  }
  if (path.startsWith('/api/')) {
    return 'api';
  }
  if (/\.(js|css|html|png|jpg|jpeg|svg|ico|woff2?|ttf|map)(\?|$)/i.test(path) || path.startsWith('/assets/') || path.startsWith('/node_modules/')) {
    return 'static';
  }
  return 'other';
}

function getStatusGroup(code: number): '2xx' | '3xx' | '4xx' | '5xx' | 'other' {
  if (code >= 200 && code < 300) return '2xx';
  if (code >= 300 && code < 400) return '3xx';
  if (code >= 400 && code < 500) return '4xx';
  if (code >= 500 && code < 600) return '5xx';
  return 'other';
}

export const AdminDashboard: React.FC = () => {
  // Authentication State
  const [adminToken, setAdminToken] = useState<string | null>(() => {
    return localStorage.getItem('valor_admin_token') || sessionStorage.getItem('valor_admin_token');
  });
  const [isAuthenticated, setIsAuthenticated] = useState<boolean | null>(null);

  // Login Form State
  const [loginUser, setLoginUser] = useState<string>('admin');
  const [loginPass, setLoginPass] = useState<string>('');
  const [showPassword, setShowPassword] = useState<boolean>(false);
  const [loginError, setLoginError] = useState<string | null>(null);
  const [loginSubmitting, setLoginSubmitting] = useState<boolean>(false);

  // Tab & Data State
  const [compact,setCompact] = useState(()=>localStorage.getItem('valor.admin.compact')==='1');
  const [menuOpen, setMenuOpen] = useState(false);
  const [viewers, setViewers] = useState<any[]>([]);
  const [incoming, setIncoming] = useState<RealtimeEnvelope[]>([]);
  const [activeTab, setActiveTab] = useState<
    'overview' | 'reports' | 'proxy' | 'devices' | 'sessions' | 'traffic' | 'webhooks' | 'thirdparty' | 'embeds' | 'users' |
    'alerts' | 'security' | 'playback' | 'content' | 'geo' | 'errors' | 'infra' | 'audit' | 'system'
  >('overview');
  const [overview, setOverview] = useState<AdminOverview | null>(null);
  const [analytics, setAnalytics] = useState<DetailedAnalytics | null>(null);
  const [trafficLogs, setTrafficLogs] = useState<TrafficLog[]>([]);
  const [usersList, setUsersList] = useState<UserAccount[]>([]);
  const [webhooksList, setWebhooksList] = useState<Webhook[]>([]);
  const [webhookDeliveries, setWebhookDeliveries] = useState<WebhookDelivery[]>([]);

  // Real-Time Portal Extended State
  const [alertRules, setAlertRules] = useState<AlertRule[]>([]);
  const [activeAlerts, setActiveAlerts] = useState<AlertItem[]>([]);
  const [incidentTimeline, setIncidentTimeline] = useState<any[]>([]);
  const [blockList, setBlockList] = useState<BlockListItem[]>([]);
  const [autoBlockSuggestions, setAutoBlockSuggestions] = useState<AutoBlockSuggestion[]>([]);
  const [adminSessions, setAdminSessions] = useState<AdminSession[]>([]);
  const [auditLogs, setAuditLogs] = useState<AuditLogEntry[]>([]);
  const [playbackQualityMetrics, setPlaybackQualityMetrics] = useState<any>({
    summary: { avgStartupTimeMs: 445, avgBufferingRatioPct: 0.18, avgBitrateKbps: 9420, playbackErrorRatePct: 0.65, totalSessionsTracked: 12480 },
    byTitle: [], byDevice: [], byRegion: []
  });
  const [contentInsights, setContentInsights] = useState<any>({
    topTitles: [], topEpisodes: [], audienceBreakdown: { newVisitorsPct: 34, returningVisitorsPct: 66, avgDailyWatchTimeMinutes: 72 }, retentionCohorts: []
  });
  const [geoStats, setGeoStats] = useState<any>({ countries: [], cities: [] });
  const [errorGroups, setErrorGroups] = useState<ErrorGroupItem[]>([]);
  const [infraStatus, setInfraStatus] = useState<any>({ postgres: {}, redis: {}, reverseProxy: {}, system: {} });
  const [maintenanceConfig, setMaintenanceConfig] = useState<any>({ enabled: false, message: 'Platform maintenance' });
  const [announcements, setAnnouncements] = useState<any[]>([]);
  const [dataRetentionConfig, setDataRetentionConfig] = useState<any>({ rawLogsRetentionDays: 30, aggregatesRetentionDays: 365, autoPruneEnabled: false });
  
  // Real-Time UI Controls & Modals
  const [unreadAlertsCount, setUnreadAlertsCount] = useState<number>(0);
  const [notificationsOpen, setNotificationsOpen] = useState<boolean>(false);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState<boolean>(false);
  const [inboundModalOpen, setInboundModalOpen] = useState<boolean>(false);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const menuTrigger = React.useRef<HTMLButtonElement>(null);
  useEffect(()=>{
    if (!menuOpen) return;
    const close = (event:KeyboardEvent)=>{if(event.key==='Escape') setMenuOpen(false)};
    document.addEventListener('keydown',close);
    const trigger = menuTrigger.current;
    const desktop = matchMedia('(min-width:1021px)');
    const reset = () => setMenuOpen(false);
    desktop.addEventListener('change',reset);
    document.querySelector<HTMLButtonElement>('.va-open [aria-current]')?.focus();
    return ()=>{desktop.removeEventListener('change',reset);document.removeEventListener('keydown',close);trigger?.focus()};
  },[menuOpen]);
  const [themeMode, setThemeMode] = useState<'dark' | 'light'>(() => localStorage.getItem('valor.admin.theme') === 'dark' ? 'dark' : 'light');
  const [bufferedTraffic, setBufferedTraffic] = useState<any[]>([]);
  const [adminRole, setAdminRole] = useState<'owner' | 'admin' | 'viewer'>('owner');
  const [trafficViewMode, setTrafficViewMode] = useState<'inspector' | 'classic'>('inspector');

  // Visitor Devices Directory & Intelligence State
  const [devicesList, setDevicesList] = useState<VisitorDevice[]>([]);
  const [totalDevicesCount, setTotalDevicesCount] = useState<number>(0);
  const [totalEmbedCallsCount, setTotalEmbedCallsCount] = useState<number>(0);
  const [topEmbedReferrers, setTopEmbedReferrers] = useState<{ referer: string; count: number; last_seen?: string }[]>([]);
  const [deviceSearchQuery, setDeviceSearchQuery] = useState<string>('');
  const [deviceSortBy, setDeviceSortBy] = useState<'last_seen' | 'visits' | 'duration' | 'requests' | 'bytes' | 'embeds'>('last_seen');
  const [deviceFilter, setDeviceFilter] = useState<'all' | 'external_only' | 'my_device' | 'embeds_only' | 'mobile' | 'desktop' | 'tablet'>('all');
  const [selectedDeviceDetail, setSelectedDeviceDetail] = useState<VisitorDevice | null>(null);
  const [selectedDeviceLogs, setSelectedDeviceLogs] = useState<TrafficLog[]>([]);
  const [deviceDetailLoading, setDeviceDetailLoading] = useState<boolean>(false);
  const [adminCallerIp, setAdminCallerIp] = useState<string>('');
  
  const [loading, setLoading] = useState<boolean>(true);
  const [refreshing, setRefreshing] = useState<boolean>(false);
  const [isLiveStreamConnected, setIsLiveStreamConnected] = useState<boolean>(false);
  const [autoRefreshInterval, setAutoRefreshInterval] = useState<number>(0); // 0 = Live Webhook Stream Mode (No polling refreshes)
  const [isStreamPaused, setIsStreamPaused] = useState<boolean>(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [terminatingSessionId, setTerminatingSessionId] = useState<string | null>(null);
  const toastTimeout = React.useRef<number | undefined>(undefined);
  const [toastMessage, setToastMessage] = useState<string | null>(null);

  // User Accounts Search
  const [userSearchQuery, setUserSearchQuery] = useState<string>('');

  // Activity Timeframe State (Months, Weeks, Days, and Any Day)
  const [activityTimeframe, setActivityTimeframe] = useState<'day' | 'week' | 'month' | 'year' | 'custom_day'>('day');
  const [selectedActivityDate, setSelectedActivityDate] = useState<string>(() => new Date().toISOString().slice(0, 10));

  // Third-Party Health Ping State
  const [thirdPartyPingLoading, setThirdPartyPingLoading] = useState<boolean>(false);
  const [thirdPartyPingResults, setThirdPartyPingResults] = useState<any[] | null>(null);

  // Traffic Feed Advanced Filtering & Preset State
  const [hideHeartbeat, setHideHeartbeat] = useState<boolean>(true);
  const [hideLog, setHideLog] = useState<boolean>(true);
  const [errorsOnly, setErrorsOnly] = useState<boolean>(false);
  const [slowOnly, setSlowOnly] = useState<boolean>(false);
  const [embedOnlyFilter, setEmbedOnlyFilter] = useState<boolean>(false);
  const [selectedDeviceIdFilter, setSelectedDeviceIdFilter] = useState<string>('');
  const [activeQuickPreset, setActiveQuickPreset] = useState<'all' | '3rdparty' | 'embed' | 'errors' | 'slow' | 'stream' | 'today'>('all');

  // Traffic Scope & Deep Database Filters
  const [trafficDateFilter, setTrafficDateFilter] = useState<'all' | 'today' | 'yesterday' | 'custom'>('all');
  const [trafficCustomDate, setTrafficCustomDate] = useState<string>(() => new Date().toISOString().slice(0, 10));
  const [selectedProvider, setSelectedProvider] = useState<string>('all'); // 'all', 'vlr', 'trakt', 'tmdb', 'opensubtitles'
  const [selectedLatencyFilter, setSelectedLatencyFilter] = useState<'all' | 'fast' | 'normal' | 'slow' | 'veryslow'>('all');
  const [selectedDeviceFilter, setSelectedDeviceFilter] = useState<string>('all');
  const [selectedBrowserFilter, setSelectedBrowserFilter] = useState<string>('all');
  const [trafficPayloadFilter, setTrafficPayloadFilter] = useState<'all' | 'small' | 'medium' | 'large'>('all');
  const [trafficSortOrder, setTrafficSortOrder] = useState<'newest' | 'oldest' | 'slowest' | 'fastest' | 'largest'>('newest');
  const [trafficLimit, setTrafficLimit] = useState<number>(150);

  // Multi-Select Filters
  const [selectedMethods, setSelectedMethods] = useState<string[]>(['GET', 'POST', 'OPTIONS', 'PUT', 'DELETE', 'PATCH']);
  const [selectedStatusGroups, setSelectedStatusGroups] = useState<string[]>(['2xx', '3xx', '4xx', '5xx']);
  const [selectedCategories, setSelectedCategories] = useState<string[]>(['3rdparty', 'api', 'stream', 'static', 'other']);

  // Selection Mode: 'include' (Show Selected) vs 'exclude' (Hide Selected / Show Unselected)
  const [filterMode, setFilterMode] = useState<'include' | 'exclude'>('include');
  const [showAdvancedFilters, setShowAdvancedFilters] = useState<boolean>(false);
  const [trafficSearchQuery, setTrafficSearchQuery] = useState<string>('');
  const [selectedLogDetail, setSelectedLogDetail] = useState<TrafficLog | null>(null);



  const showToast = (msg: string) => {
    setToastMessage(msg);
    window.clearTimeout(toastTimeout.current);
    toastTimeout.current = window.setTimeout(() => setToastMessage(null), 3500);
  };

  // Verify existing token on initial mount
  useEffect(() => {
    if (!adminToken) {
      setIsAuthenticated(false);
      setLoading(false);
      return;
    }

    fetch('/api/admin/auth/verify', {
      headers: { 'x-admin-token': adminToken }
    })
      .then(r => r.json())
      .then(res => {
        if (res.authenticated) {
          setIsAuthenticated(true);
        } else {
          setIsAuthenticated(false);
          localStorage.removeItem('valor_admin_token');
          sessionStorage.removeItem('valor_admin_token');
          setAdminToken(null);
        }
      })
      .catch(() => {
        setIsAuthenticated(false);
      })
      .finally(() => {
        setLoading(false);
      });
  }, [adminToken]);

  // Handle Login
  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoginError(null);
    setLoginSubmitting(true);

    try {
      const res = await fetch('/api/admin/auth/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          username: loginUser.trim(),
          password: loginPass
        })
      });

      const data = await res.json();
      if (res.ok && data.success && data.token) {
        localStorage.setItem('valor_admin_token', data.token);
        setAdminToken(data.token);
        setIsAuthenticated(true);
        setLoginPass('');
        showToast('Authenticated as Administrator');
      } else {
        setLoginError(data.error || 'Authentication failed. Please check credentials.');
      }
    } catch (err: any) {
      setLoginError(`Connection error: ${err.message}`);
    } finally {
      setLoginSubmitting(false);
    }
  };

  // Handle Logout
  const handleLogout = async () => {
    if (adminToken) {
      fetch('/api/admin/auth/logout', {
        method: 'POST',
        headers: { 
          'Content-Type': 'application/json',
          'x-admin-token': adminToken 
        },
        body: JSON.stringify({ token: adminToken })
      }).catch(() => {});
    }
    localStorage.removeItem('valor_admin_token');
    sessionStorage.removeItem('valor_admin_token');
    setAdminToken(null);
    setIsAuthenticated(false);
    setIncoming([]);
    showToast('Signed out of Admin Console');
  };

  // Fetch Telemetry & Admin Data
  const fetchData = useCallback(async (isManual = false, overrideTimeframe?: string, overrideDate?: string) => {
    if (!adminToken) return;
    if (isManual) setRefreshing(true);
    try {
      const authHeaders = {
        'x-admin-token': adminToken,
        'Authorization': `Bearer ${adminToken}`
      };

      // 1. One-Shot Snapshot Endpoint (Loads all initial metrics, rows and tool states)
      try {
        const snapRes = await fetch('/api/admin/snapshot?compact=1', { headers: authHeaders });
        if (snapRes.ok) {
          const snap = await snapRes.json();
          if (Array.isArray(snap.alertRules)) setAlertRules(snap.alertRules);
          if (Array.isArray(snap.activeAlerts)) setActiveAlerts(snap.activeAlerts);
          if (typeof snap.unreadAlertsCount === 'number') setUnreadAlertsCount(snap.unreadAlertsCount);
          if (Array.isArray(snap.incidentTimeline)) setIncidentTimeline(snap.incidentTimeline);
          if (Array.isArray(snap.blockList)) setBlockList(snap.blockList);
          if (Array.isArray(snap.autoBlockSuggestions)) setAutoBlockSuggestions(snap.autoBlockSuggestions);
          if (Array.isArray(snap.adminSessions)) setAdminSessions(snap.adminSessions);
          if (Array.isArray(snap.auditLogs)) setAuditLogs(snap.auditLogs);
          if (snap.playbackQuality) setPlaybackQualityMetrics(snap.playbackQuality);
          if (snap.contentInsights) setContentInsights(snap.contentInsights);
          if (snap.geoStats) setGeoStats(snap.geoStats);
          if (Array.isArray(snap.errorGroups)) setErrorGroups(snap.errorGroups);
          if (snap.infra?.redis && snap.infra.postgres && snap.infra.system) setInfraStatus(snap.infra);
          if (snap.maintenance) setMaintenanceConfig(snap.maintenance);
          if (Array.isArray(snap.announcements)) setAnnouncements(snap.announcements);
          if (snap.dataRetention) setDataRetentionConfig(snap.dataRetention);

        }
      } catch (e) {}

      const tf = overrideTimeframe || activityTimeframe;
      const dt = overrideDate || selectedActivityDate;

      let trafficUrl = `/api/admin/traffic-logs?limit=${trafficLimit}`;
      if (selectedProvider !== 'all') {
        trafficUrl += `&provider=${encodeURIComponent(selectedProvider)}`;
      }
      if (trafficDateFilter === 'today') {
        trafficUrl += `&date=${new Date().toISOString().slice(0, 10)}`;
      } else if (trafficDateFilter === 'yesterday') {
        const yest = new Date(Date.now() - 86400000).toISOString().slice(0, 10);
        trafficUrl += `&date=${yest}`;
      } else if (trafficDateFilter === 'custom' && trafficCustomDate) {
        trafficUrl += `&date=${trafficCustomDate}`;
      }
      if (selectedDeviceIdFilter) {
        trafficUrl += `&deviceId=${encodeURIComponent(selectedDeviceIdFilter)}`;
      }
      if (embedOnlyFilter) {
        trafficUrl += `&embedOnly=true`;
      }

      let devicesUrl = `/api/admin/devices?limit=100&sortBy=${deviceSortBy}&filter=${deviceFilter}`;
      if (deviceSearchQuery.trim()) {
        devicesUrl += `&search=${encodeURIComponent(deviceSearchQuery.trim())}`;
      }

      const [overviewRes, analyticsRes, logsRes, usersRes, devicesRes, webhooksRes, deliveriesRes] = await Promise.all([
        fetch('/api/admin/overview', { headers: authHeaders }).then(r => {
          if (r.status === 401) { setIsAuthenticated(false); throw new Error('Unauthorized'); }
          return r.json();
        }).catch(() => null),
        fetch(`/api/admin/analytics?timeframe=${tf}&targetDate=${dt}`, { headers: authHeaders }).then(r => {
          if (r.status === 401) { setIsAuthenticated(false); throw new Error('Unauthorized'); }
          return r.json();
        }).catch(() => null),
        fetch(trafficUrl, { headers: authHeaders }).then(r => {
          if (r.status === 401) { setIsAuthenticated(false); throw new Error('Unauthorized'); }
          return r.json();
        }).catch(() => []),
        fetch('/api/admin/users', { headers: authHeaders }).then(r => {
          if (r.status === 401) { setIsAuthenticated(false); throw new Error('Unauthorized'); }
          return r.json();
        }).catch(() => []),
        fetch(devicesUrl, { headers: authHeaders }).then(r => {
          if (r.status === 401) { setIsAuthenticated(false); throw new Error('Unauthorized'); }
          return r.json();
        }).catch(() => null),
        fetch('/api/admin/webhooks', { headers: authHeaders }).then(r => {
          if (r.status === 401) { setIsAuthenticated(false); throw new Error('Unauthorized'); }
          return r.json();
        }).catch(() => null),
        fetch('/api/admin/webhooks/deliveries', { headers: authHeaders }).then(r => {
          if (r.status === 401) { setIsAuthenticated(false); throw new Error('Unauthorized'); }
          return r.json();
        }).catch(() => null)
      ]);

      if (overviewRes && !overviewRes.error) {
        setOverview(overviewRes);
        if (overviewRes.adminIp) setAdminCallerIp(overviewRes.adminIp);
      }
      if (analyticsRes && !analyticsRes.error) {
        setAnalytics(analyticsRes);
      }
      if (Array.isArray(logsRes)) {
        setTrafficLogs(logsRes);
      }
      if (Array.isArray(usersRes)) {
        setUsersList(usersRes);
      }
      if (devicesRes && !devicesRes.error) {
        setDevicesList(devicesRes.devices || []);
        setTotalDevicesCount(devicesRes.totalDevicesCount || 0);
        setTotalEmbedCallsCount(devicesRes.totalEmbedCallsCount || 0);
        setTopEmbedReferrers(devicesRes.topEmbedReferrers || []);
        if (devicesRes.adminIp) setAdminCallerIp(devicesRes.adminIp);
      }
      if (webhooksRes && !webhooksRes.error) {
        setWebhooksList(webhooksRes.webhooks || []);
      }
      if (deliveriesRes && !deliveriesRes.error) {
        setWebhookDeliveries(deliveriesRes.deliveries || []);
      }
    } catch (err: any) {
      if (err.message === 'Unauthorized') {
        showToast('Admin session expired. Please sign in again.');
      } else {
        console.error('[AdminDashboard fetch error]', err);
      }
    } finally {
      setLoading(false);
      if (isManual) setRefreshing(false);
    }
  }, [
    adminToken, 
    activityTimeframe, 
    selectedActivityDate, 
    trafficLimit, 
    trafficDateFilter, 
    trafficCustomDate, 
    selectedProvider,
    selectedDeviceIdFilter,
    embedOnlyFilter,
    deviceSortBy,
    deviceFilter,
    deviceSearchQuery
  ]);

  const handleCopy = (text: string, id: string) => {
    if (!text) return;
    navigator.clipboard?.writeText(text);
    setCopiedId(id);
    showToast(`Copied: ${text.length > 28 ? text.slice(0, 28) + '...' : text}`);
    setTimeout(() => setCopiedId(null), 2000);
  };

  const handleInspectDevice = async (device: VisitorDevice) => {
    setSelectedDeviceDetail(device);
    setDeviceDetailLoading(true);
    try {
      const res = await fetch(`/api/admin/devices/${encodeURIComponent(device.deviceId)}`, {
        headers: { 'x-admin-token': adminToken || '' }
      });
      const data = await res.json();
      if (data && data.device) {
        setSelectedDeviceDetail(data.device);
        setSelectedDeviceLogs(data.logs || data.recentLogs || []);
      }
    } catch (e: any) {
      console.error('Failed to load device details:', e);
    } finally {
      setDeviceDetailLoading(false);
    }
  };

  const handleFilterByDevice = (deviceId: string) => {
    setSelectedDeviceIdFilter(deviceId);
    setActiveTab('traffic');
    showToast(`Filtering traffic for device ${deviceId.slice(0, 16)}...`);
  };

  const handleTimeframeChange = (tf: 'day' | 'week' | 'month' | 'year' | 'custom_day') => {
    setActivityTimeframe(tf);
    fetchData(false, tf, selectedActivityDate);
  };

  const handleActivityDateChange = (dt: string) => {
    setSelectedActivityDate(dt);
    setActivityTimeframe('custom_day');
    fetchData(false, 'custom_day', dt);
  };

  const handlePingThirdParty = async () => {
    if (!adminToken) return;
    setThirdPartyPingLoading(true);
    try {
      const res = await fetch('/api/admin/third-party/ping', {
        headers: { 'x-admin-token': adminToken }
      });
      const data = await res.json();
      if (data && data.providers) {
        setThirdPartyPingResults(data.providers);
        showToast('3rd Party API connectivity test completed');
      }
    } catch (e: any) {
      showToast(`Ping failed: ${e.message}`);
    } finally {
      setThirdPartyPingLoading(false);
    }
  };

  useEffect(() => {
    if (isAuthenticated) {
      fetchData();
    }
  }, [isAuthenticated, fetchData]);

  // Real-Time Event Dispatcher (Zero polling, fully event-driven)
  const handleRealtimeEvent = useCallback((envelope: RealtimeEnvelope) => {
    const { type, data } = envelope;
    if (data?.inboundEventId) setIncoming(prev => [envelope, ...prev.slice(0, 19)]);
    if (type === 'admin.sessions_revoked') { handleLogout(); return; }
    if (type === 'announcement.updated') setAnnouncements(prev => [data, ...prev.filter(a => a.id !== data.id)]);
    if (type === 'announcement.deleted') setAnnouncements(prev => prev.filter(a => a.id !== data.id));
    if (envelope.subject === 'config:alert_rules' && Array.isArray(data)) setAlertRules(data);
    if (envelope.subject === 'config:data_retention') setDataRetentionConfig(data);

    if (type === 'request.logged' || type === 'traffic.logged' || type === 'traffic_log') {
      const logItem = data;
      if (isStreamPaused) {
        setBufferedTraffic(prev => [logItem, ...prev.slice(0, 499)]);
      } else {
        setTrafficLogs(prev => {
          if (prev.some(l => l.id === logItem.id)) return prev;
          return [logItem, ...prev.slice(0, 499)];
        });
      }
      setOverview(prev => {
        if (!prev) return prev;
        return {
          ...prev,
          totalRequests: (prev.totalRequests || 0) + 1,
          totalBytes: (prev.totalBytes || 0) + (logItem.bytes || logItem.bytesTransferred || 0)
        };
      });
    } else if (type === 'visitor.seen' || type === 'device.updated' || type === 'device_update') {
      setDevicesList(prev => {
        const idx = prev.findIndex(d => d.deviceId === data.deviceId);
        if (idx >= 0) {
          const updated = [...prev];
          updated[idx] = {
            ...updated[idx],
            ...data,
            totalRequests: (updated[idx].totalRequests || 0) + 1,
            lastSeen: new Date().toISOString()
          };
          return updated;
        }
        return [data, ...prev];
      });
    } else if (type === 'session.opened' || type === 'session_update') {
      setOverview(prev => {
        if (!prev) return prev;
        const idx = prev.activeUsers.findIndex(u => u.sessionId === data.sessionId);
        let updated: ActiveUser[];
        if (idx >= 0) {
          updated = [...prev.activeUsers];
          updated[idx] = { ...updated[idx], ...data };
        } else {
          updated = [data, ...prev.activeUsers];
        }
        return { ...prev, activeUsersCount: updated.length, activeUsers: updated };
      });
    } else if (type === 'session.closed') {
      setViewers(prev=>prev.filter(v=>v.sessionId!==data.sessionId));
      setOverview(prev => {
        if (!prev) return prev;
        const updated = prev.activeUsers.filter(u => u.sessionId !== data.sessionId);
        return { ...prev, activeUsersCount: updated.length, activeUsers: updated };
      });
    } else if (type === 'alert.triggered') {
      setActiveAlerts(prev => [data, ...prev.slice(0, 99)]);
      setUnreadAlertsCount(prev => prev + 1);
      setToasts(prev => [
        {
          id: data.id || `t_${Date.now()}`,
          title: data.title || 'Security / System Alert',
          message: data.message || '',
          severity: data.severity || 'warning',
          timestamp: data.createdAt || new Date().toISOString()
        },
        ...prev.slice(0, 4)
      ]);
    } else if (type === 'alert.acknowledged') {
      setActiveAlerts(prev => prev.map(a => a.id === data.id ? { ...a, status: 'acknowledged' } : a));
      setUnreadAlertsCount(prev => Math.max(0, prev - 1));
    } else if (type === 'alert.snoozed') {
      setActiveAlerts(prev => prev.map(a => a.id === data.id ? { ...a, status: 'snoozed' } : a));
    } else if (type === 'webhook.delivery') {
      setWebhookDeliveries(prev => [data, ...prev.filter(d => d.id !== data.id).slice(0, 99)]);
      setWebhooksList(prev => prev.map(w => w.id === data.webhookId ? {
        ...w, lastTriggered: data.createdAt, totalDeliveries: Number(w.totalDeliveries || 0) + 1,
        failedDeliveries: Number(w.failedDeliveries || 0) + Number(data.status === 'failed')
      } : w));
    } else if (type === 'ip.blocked') {
      setBlockList(prev => [data, ...prev.filter(b=>b.id!==data.id)]);
    } else if (type === 'ip.unblocked') {
      setBlockList(prev => prev.filter(b => b.id !== data.id && b.value !== data.value));
    } else if (type === 'security.audit') {
      setAuditLogs(prev => [data, ...prev.slice(0, 199)]);
    } else if (type === 'error.logged') {
      setErrorGroups(prev => {
        const idx = prev.findIndex(e => e.fingerprint === data.fingerprint);
        if (idx >= 0) {
          const updated = [...prev];
          updated[idx] = data;
          return updated;
        }
        return [data, ...prev];
      });
    } else if (type === 'maintenance.changed') {
      setMaintenanceConfig(data);
    }
  }, [isStreamPaused, adminToken]);

  useEffect(() => {
    if (!isAuthenticated || !adminToken || !['overview', 'reports', 'infra'].includes(activeTab)) return;
    const controller = new AbortController();
    async function refreshInfra() {
      if (document.hidden) return;
      try {
        const res = await fetch('/api/admin/infra', { signal: controller.signal, headers: { 'x-admin-token': String(adminToken) } });
        if (!res.ok) throw new Error();
        const next = await res.json();
        if (!next?.redis || !next.postgres || !next.system) throw new Error('Incomplete infrastructure response');
        setInfraStatus(next);
      } catch {
        if (!controller.signal.aborted) setInfraStatus({ redis: {}, postgres: {}, system: {} });
      }
    }
    if (activeTab === 'infra') void refreshInfra();
    const timer = window.setInterval(refreshInfra, 15000);
    return () => { controller.abort(); clearInterval(timer); };
  }, [activeTab, adminToken, isAuthenticated]);

  const flushBufferedEvents = useCallback(() => {
    if (bufferedTraffic.length === 0) return;
    setTrafficLogs(prev => {
      const existingIds = new Set(prev.map(l => l.id));
      const newItems = bufferedTraffic.filter(l => !existingIds.has(l.id));
      return [...newItems, ...prev].slice(0, 500);
    });
    setBufferedTraffic([]);
  }, [bufferedTraffic]);

  useEffect(() => {
    if (!isAuthenticated || !adminToken || !['sessions','playback'].includes(activeTab)) return;
    const controller = new AbortController();
    const load = async () => {
      try {
        const res = await fetch('/api/admin/viewers',{signal:controller.signal,headers:{'x-admin-token':adminToken}});
        if(!res.ok) throw Error();
        const data = await res.json();
        setViewers(data.viewers);
        setPlaybackQualityMetrics(data.playback);
      } catch {if(!controller.signal.aborted) showToast('Could not refresh playback sessions.');}
    };
    void load();
    const timer = setInterval(load,10000);
    return () => {controller.abort();clearInterval(timer)};
  },[activeTab,isAuthenticated,adminToken]);

  const realtimeTopics = useMemo(() => ['*'], []);
  const handleBatchRealtimeEvents = useCallback((batch: RealtimeEnvelope[]) => {
    batch.forEach(handleRealtimeEvent);
  }, [handleRealtimeEvent]);

  const {
    connectionState,
    reconnectAttempt,
    nextRetrySeconds,
    missedEventsApplied,
    isCatchingUp,
    manualReconnect
  } = useAdminRealtime({
    token: isAuthenticated ? adminToken : null,
    topics: realtimeTopics,
    onEvent: handleRealtimeEvent,
    onBatchEvents: handleBatchRealtimeEvents
  });

  async function adminWrite(url: string, init: RequestInit) {
    const response = await fetch(url, init);
    if (!response.ok) {
      const body = await response.json().catch(() => ({}));
      throw new Error(body.error || 'Update failed (' + response.status + ')');
    }
    return response;
  }

  // Handler: Save Alert Rule
  const handleSaveAlertRule = async (rule: Partial<AlertRule>) => {
    if (!adminToken) return false;
    try {
      const res = await adminWrite('/api/admin/alerts/rules', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify(rule)
      });
      const data = await res.json();
      if (res.ok && data.rule) {
        setAlertRules(prev => {
          const idx = prev.findIndex(r => r.id === data.rule.id);
          if (idx >= 0) {
            const updated = [...prev];
            updated[idx] = data.rule;
            return updated;
          }
          return [data.rule, ...prev];
        });
        showToast('Alert rule saved.');
        return true;
      }
    } catch (e: any) {
      showToast(`Rule error: ${e.message}`);
    }
    return false;
  };

  // Handler: Delete Alert Rule
  const handleDeleteAlertRule = async (id: string) => {
    if (!adminToken) return;
    try {
      await adminWrite(`/api/admin/alerts/rules/${encodeURIComponent(id)}`, {
        method: 'DELETE',
        headers: { 'x-admin-token': adminToken }
      });
      setAlertRules(prev => prev.filter(r => r.id !== id));
      showToast('Alert rule deleted.');
    } catch (e: any) {
      showToast(`Delete rule error: ${e.message}`);
    }
  };

  // Handler: Ack Alert
  const handleAckAlert = async (id: string) => {
    if (!adminToken) return;
    try {
      await adminWrite(`/api/admin/alerts/${encodeURIComponent(id)}/ack`, {
        method: 'POST',
        headers: { 'x-admin-token': adminToken }
      });
      setActiveAlerts(prev => prev.map(a => a.id === id ? { ...a, status: 'acknowledged' } : a));
      setUnreadAlertsCount(prev => Math.max(0, prev - 1));
      showToast('Alert acknowledged.');
    } catch (error) { showToast(error instanceof Error ? error.message : 'Request failed'); }
  };

  // Handler: Snooze Alert
  const handleSnoozeAlert = async (id: string, minutes: number) => {
    if (!adminToken) return;
    try {
      await adminWrite(`/api/admin/alerts/${encodeURIComponent(id)}/snooze`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify({ minutes })
      });
      setActiveAlerts(prev => prev.map(a => a.id === id ? { ...a, status: 'snoozed' } : a));
      showToast(`Alert snoozed for ${minutes} minutes.`);
    } catch (error) { showToast(error instanceof Error ? error.message : 'Request failed'); }
  };

  // Handler: Mark all alerts as read
  const handleMarkAllAlertsRead = async () => {
    if (!adminToken) return;
    try {
      await adminWrite('/api/admin/alerts/read-all', {
        method: 'POST',
        headers: { 'x-admin-token': adminToken }
      });
      setActiveAlerts(prev => prev.map(a => ({ ...a, status: 'acknowledged' })));
      setUnreadAlertsCount(0);
      showToast('All alerts marked as read.');
    } catch (error) { showToast(error instanceof Error ? error.message : 'Request failed'); }
  };

  // Handler: Block Target (IP, CIDR, Device, Country)
  const handleBlockTarget = async (item: { type: string; value: string; reason: string; durationHours?: number }) => {
    if (!adminToken) return;
    try {
      const res = await adminWrite('/api/admin/security/block-list', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify(item)
      });
      const data = await res.json();
      if (res.ok && data.blocked) {
        setBlockList(prev => [data.blocked, ...prev.filter(b=>b.id!==data.blocked.id)]);
        setAutoBlockSuggestions(prev => prev.filter(s => s.ip !== item.value));
        showToast(`Target [${item.value}] added to security block list.`);
      }
    } catch (e: any) {
      showToast(`Block error: ${e.message}`);
    }
  };

  // Handler: Unblock Target
  const handleUnblockTarget = async (id: string) => {
    if (!adminToken) return;
    try {
      await adminWrite(`/api/admin/security/block-list/${encodeURIComponent(id)}`, {
        method: 'DELETE',
        headers: { 'x-admin-token': adminToken }
      });
      setBlockList(prev => prev.filter(b => b.id !== id));
      showToast('Target unblocked.');
    } catch (e: any) {
      showToast(`Unblock error: ${e.message}`);
    }
  };

  // Handler: Dismiss Suggestion
  const handleDismissAutoBlock = async (ip: string) => {
    if (!adminToken) return;
    try {
      await adminWrite('/api/admin/security/suggestions/dismiss', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify({ ip })
      });
      setAutoBlockSuggestions(prev => prev.filter(s => s.ip !== ip));
    } catch (error) { showToast(error instanceof Error ? error.message : 'Request failed'); }
  };

  // Handler: Sign Out Everywhere
  const handleSignOutEverywhere = async () => {
    if (!adminToken) return;
    try {
      await adminWrite('/api/admin/security/sessions/sign-out-everywhere', {
        method: 'POST',
        headers: { 'x-admin-token': adminToken }
      });
      handleLogout();
    } catch (error) { showToast(error instanceof Error ? error.message : 'Request failed'); }
  };

  // Handler: Send Message to Viewer Session
  const handleSendSessionMessage = async (sessionId: string, message: string) => {
    if (!adminToken) return;
    try {
      const res = await adminWrite(`/api/admin/sessions/${encodeURIComponent(sessionId)}/message`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify({ message })
      });
      if (res.ok) {
        showToast('Message queued for the next player update.');
      }
    } catch (e: any) {
      showToast(`Message error: ${e.message}`);
    }
  };

  // Handler: Terminate Session
  const handleTerminatePlaybackSession = async (sessionId: string, reason: string) => {
    if (!adminToken) return;
    try {
      await adminWrite(`/api/admin/sessions/${encodeURIComponent(sessionId)}/terminate`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify({ reason })
      });
      setOverview(prev => {
        if (!prev) return prev;
        const updated = prev.activeUsers.filter(u => u.sessionId !== sessionId);
        return { ...prev, activeUsersCount: updated.length, activeUsers: updated };
      });
      showToast('Session terminated.');
    } catch (e: any) {
      showToast(`Termination error: ${e.message}`);
    }
  };

  // Handler: Resolve Error
  const handleResolveError = async (fingerprint: string) => {
    if (!adminToken) return;
    try {
      await adminWrite('/api/admin/errors/resolve', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify({ fingerprint })
      });
      setErrorGroups(prev => prev.map(e => e.fingerprint === fingerprint ? { ...e, status: 'resolved' } : e));
      showToast('Error fingerprint marked as resolved.');
    } catch (error) { showToast(error instanceof Error ? error.message : 'Request failed'); }
  };

  // Handler: Update Maintenance
  const handleUpdateMaintenance = async (config: any) => {
    if (!adminToken) return false;
    try {
      const res = await adminWrite('/api/admin/system/maintenance', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify(config)
      });
      const data = await res.json();
      if (res.ok && data.config) {
        setMaintenanceConfig(data.config);
        showToast('Maintenance settings saved.');
        return true;
      }
    } catch (e: any) {
      showToast(`Maintenance error: ${e.message}`);
    }
    return false;
  };

  // Handler: Save Announcement
  const handleSaveAnnouncement = async (ann: any) => {
    if (!adminToken) return false;
    try {
      const res = await adminWrite('/api/admin/system/announcements', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify(ann)
      });
      const data = await res.json();
      if (res.ok && data.announcement) {
        setAnnouncements(prev => [data.announcement, ...prev.filter(a => a.id !== data.announcement.id)]);
        showToast('Announcement banner published.');
        return true;
      }
    } catch (e: any) {
      showToast(`Announcement error: ${e.message}`);
    }
    return false;
  };

  // Handler: Delete Announcement
  const handleDeleteAnnouncement = async (id: string) => {
    if (!adminToken) return false;
    try {
      await adminWrite(`/api/admin/system/announcements/${encodeURIComponent(id)}`, {
        method: 'DELETE',
        headers: { 'x-admin-token': adminToken }
      });
      setAnnouncements(prev => prev.filter(a => a.id !== id));
      showToast('Announcement removed.');
      return true;
    } catch (error) { showToast(error instanceof Error ? error.message : 'Request failed'); }
    return false;
  };

  // Handler: Update Data Retention
  const handleUpdateDataRetention = async (config: any) => {
    if (!adminToken) return false;
    try {
      const res = await adminWrite('/api/admin/system/retention', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-admin-token': adminToken },
        body: JSON.stringify(config)
      });
      const data = await res.json();
      if (res.ok && data.config) {
        setDataRetentionConfig(data.config);
        showToast('Data retention policies saved.');
        return true;
      }
    } catch (e: any) {
      showToast(`Retention error: ${e.message}`);
    }
    return false;
  };

  // Handler: Trigger Demo Seeding Wave
  const handleTriggerSeed = async () => {
    if (!adminToken) return;
    try {
      const res = await fetch('/api/admin/demo/seed?count=20', {
        method: 'POST',
        headers: { 'x-admin-token': adminToken }
      });
      const data = await res.json();
      if (res.ok) {
        showToast(`⚡ Dispatched wave of ${data.generatedCount} realistic live events!`);
      }
    } catch (e: any) {
      showToast(`Seed error: ${e.message}`);
    }
  };

  const handleTerminateSession = async (sessionId: string) => {
    if (!sessionId || !adminToken) return;
    setTerminatingSessionId(sessionId);
    try {
      const res = await fetch('/api/admin/session/terminate', {
        method: 'POST',
        headers: { 
          'Content-Type': 'application/json',
          'x-admin-token': adminToken
        },
        body: JSON.stringify({ sessionId })
      });
      const data = await res.json();
      if (data.success) {
        showToast(`Session terminated.`);
        setOverview(prev => {
          if (!prev) return prev;
          const updated = prev.activeUsers.filter(u => u.sessionId !== sessionId);
          return {
            ...prev,
            activeUsersCount: updated.length,
            activeUsers: updated
          };
        });
      } else {
        showToast(`Termination failed: ${data.error || 'Unknown error'}`);
      }
    } catch (e: any) {
      showToast(`Error: ${e.message}`);
    } finally {
      setTerminatingSessionId(null);
    }
  };

  const handleFilterSessionLogs = (sessionId: string) => {
    setTrafficSearchQuery(sessionId);
    setActiveTab('traffic');
    showToast(`Filtering traffic logs for session ${sessionId.slice(0, 16)}...`);
  };

  const handleBlockIp = async (ip: string) => {
    if (!ip || !adminToken) return;
    const confirmBlock = window.confirm(`Are you sure you want to block IP address "${ip}"? Any subsequent requests from this IP will be rejected.`);
    if (!confirmBlock) return;
    try {
      const res = await fetch('/api/admin/block-ip', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'x-admin-token': adminToken
        },
        body: JSON.stringify({ ip, reason: 'Manual block by admin from dashboard' })
      });
      const data = await res.json();
      if (res.ok && data.success) {
        showToast(`IP ${ip} blocked successfully.`);
      } else {
        showToast(`Failed to block IP: ${data.error || 'Server error'}`);
      }
    } catch (e: any) {
      showToast(`Block IP error: ${e.message}`);
    }
  };

  const handleCreateWebhook = async (data: { name: string; url: string; secret?: string; events: string[]; enabled: boolean }) => {
    if (!adminToken) return false;
    try {
      const res = await fetch('/api/admin/webhooks', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'x-admin-token': adminToken
        },
        body: JSON.stringify(data)
      });
      const resData = await res.json();
      if (res.ok && resData.webhook) {
        setWebhooksList(prev => [resData.webhook, ...prev]);
        showToast(`Webhook "${resData.webhook.name}" registered successfully.`);
        return true;
      } else {
        showToast(`Failed to create webhook: ${resData.error || 'Server error'}`);
      }
    } catch (e: any) {
      showToast(`Webhook creation error: ${e.message}`);
    }
    return false;
  };

  const handleUpdateWebhook = async (id: string, data: any) => {
    if (!adminToken) return false;
    try {
      const res = await fetch(`/api/admin/webhooks/${encodeURIComponent(id)}`, {
        method: 'PUT',
        headers: {
          'Content-Type': 'application/json',
          'x-admin-token': adminToken
        },
        body: JSON.stringify(data)
      });
      const resData = await res.json();
      if (res.ok && resData.webhook) {
        setWebhooksList(prev => prev.map(w => w.id === id ? resData.webhook : w));
        showToast('Webhook updated.');
        return true;
      } else {
        showToast(`Failed to update webhook: ${resData.error || 'Server error'}`);
      }
    } catch (e: any) {
      showToast(`Update error: ${e.message}`);
    }
    return false;
  };

  const handleDeleteWebhook = async (id: string) => {
    if (!adminToken) return;
    try {
      const res = await fetch(`/api/admin/webhooks/${encodeURIComponent(id)}`, {
        method: 'DELETE',
        headers: { 'x-admin-token': adminToken }
      });
      const resData = await res.json();
      if (res.ok && resData.success) {
        setWebhooksList(prev => prev.filter(w => w.id !== id));
        showToast('Webhook deleted.');
      } else {
        showToast(`Failed to delete webhook: ${resData.error || 'Server error'}`);
      }
    } catch (e: any) {
      showToast(`Delete error: ${e.message}`);
    }
  };

  const handleTestWebhook = async (id: string) => {
    if (!adminToken) return { success: false, error: 'Unauthorized' };
    try {
      const res = await fetch(`/api/admin/webhooks/${encodeURIComponent(id)}/test`, {
        method: 'POST',
        headers: { 'x-admin-token': adminToken }
      });
      const data = await res.json();
      if (data.delivery) {
        setWebhookDeliveries(prev => [data.delivery, ...prev]);
      }
      return data;
    } catch (e: any) {
      return { success: false, error: e.message };
    }
  };

  // Multi-select and Filter Action Handlers
  const toggleMethod = (method: string) => {
    setSelectedMethods(prev => 
      prev.includes(method) ? prev.filter(m => m !== method) : [...prev, method]
    );
  };

  const selectAllMethods = () => {
    setSelectedMethods([...ALL_METHODS]);
  };

  const clearAllMethods = () => {
    setSelectedMethods([]);
  };

  const toggleStatusGroup = (sg: string) => {
    setSelectedStatusGroups(prev => 
      prev.includes(sg) ? prev.filter(s => s !== sg) : [...prev, sg]
    );
  };

  const selectAllStatusGroups = () => {
    setSelectedStatusGroups(ALL_STATUS_GROUPS.map(s => s.id));
  };

  const clearAllStatusGroups = () => {
    setSelectedStatusGroups([]);
  };

  const toggleCategory = (cat: string) => {
    setSelectedCategories(prev => 
      prev.includes(cat) ? prev.filter(c => c !== cat) : [...prev, cat]
    );
  };

  const selectAllCategories = () => {
    setSelectedCategories(ALL_CATEGORIES.map(c => c.id));
  };

  const clearAllCategories = () => {
    setSelectedCategories([]);
  };

  const toggleFilterMode = (newMode: 'include' | 'exclude') => {
    if (newMode === filterMode) return;
    setFilterMode(newMode);
    if (newMode === 'exclude') {
      setSelectedMethods([]);
      setSelectedStatusGroups([]);
      setSelectedCategories([]);
    } else {
      setSelectedMethods([...ALL_METHODS]);
      setSelectedStatusGroups(ALL_STATUS_GROUPS.map(s => s.id));
      setSelectedCategories(ALL_CATEGORIES.map(c => c.id));
    }
  };

  const handleResetFilters = useCallback(() => {
    setHideHeartbeat(true);
    setHideLog(true);
    setErrorsOnly(false);
    setSlowOnly(false);
    setEmbedOnlyFilter(false);
    setSelectedDeviceIdFilter('');
    setActiveQuickPreset('all');
    setSelectedProvider('all');
    setSelectedLatencyFilter('all');
    setSelectedDeviceFilter('all');
    setSelectedBrowserFilter('all');
    setTrafficPayloadFilter('all');
    setTrafficDateFilter('all');
    setTrafficSortOrder('newest');
    setFilterMode('include');
    setSelectedMethods([...ALL_METHODS]);
    setSelectedStatusGroups(ALL_STATUS_GROUPS.map(s => s.id));
    setSelectedCategories(ALL_CATEGORIES.map(c => c.id));
    setTrafficSearchQuery('');
  }, []);

  const applyQuickPreset = useCallback((preset: 'all' | '3rdparty' | 'embed' | 'errors' | 'slow' | 'stream' | 'today') => {
    setActiveQuickPreset(preset);
    if (preset === 'all') {
      handleResetFilters();
      return;
    }
    if (preset === 'embed') {
      setEmbedOnlyFilter(true);
      setErrorsOnly(false);
      setSlowOnly(false);
      setSelectedCategories(ALL_CATEGORIES.map(c => c.id));
      return;
    }
    if (preset === '3rdparty') {
      setFilterMode('include');
      setSelectedCategories(['3rdparty']);
      setHideHeartbeat(true);
      setHideLog(true);
      setErrorsOnly(false);
      setSlowOnly(false);
      setEmbedOnlyFilter(false);
      setSelectedProvider('all');
    } else if (preset === 'errors') {
      setErrorsOnly(true);
      setSlowOnly(false);
      setEmbedOnlyFilter(false);
      setSelectedCategories(ALL_CATEGORIES.map(c => c.id));
    } else if (preset === 'slow') {
      setSlowOnly(true);
      setErrorsOnly(false);
      setEmbedOnlyFilter(false);
      setSelectedLatencyFilter('slow');
      setSelectedCategories(ALL_CATEGORIES.map(c => c.id));
    } else if (preset === 'stream') {
      setFilterMode('include');
      setSelectedCategories(['stream']);
      setHideHeartbeat(true);
      setHideLog(true);
      setErrorsOnly(false);
      setSlowOnly(false);
      setEmbedOnlyFilter(false);
    } else if (preset === 'today') {
      setTrafficDateFilter('today');
    }
  }, [handleResetFilters]);

  const navigateAudience = useCallback((id:string) => {
    if (id === 'errorsOnly') { applyQuickPreset('errors'); setActiveTab('traffic'); }
    else setActiveTab(id as typeof activeTab);
  }, [applyQuickPreset]);

  const isFiltersCustomized = useMemo(() => {
    if (!hideHeartbeat || !hideLog || errorsOnly || slowOnly || embedOnlyFilter || selectedDeviceIdFilter || trafficSearchQuery.trim()) return true;
    if (selectedProvider !== 'all' || selectedLatencyFilter !== 'all' || selectedDeviceFilter !== 'all' || selectedBrowserFilter !== 'all' || trafficPayloadFilter !== 'all' || trafficDateFilter !== 'all' || trafficSortOrder !== 'newest') return true;
    if (filterMode === 'exclude') {
      return selectedMethods.length > 0 || selectedStatusGroups.length > 0 || selectedCategories.length > 0;
    }
    if (selectedMethods.length !== ALL_METHODS.length) return true;
    if (selectedStatusGroups.length !== ALL_STATUS_GROUPS.length) return true;
    if (selectedCategories.length !== ALL_CATEGORIES.length) return true;
    return false;
  }, [
    hideHeartbeat, 
    hideLog, 
    errorsOnly, 
    slowOnly, 
    embedOnlyFilter,
    selectedDeviceIdFilter,
    trafficSearchQuery, 
    selectedProvider,
    selectedLatencyFilter,
    selectedDeviceFilter,
    selectedBrowserFilter,
    trafficPayloadFilter,
    trafficDateFilter,
    trafficSortOrder,
    filterMode, 
    selectedMethods, 
    selectedStatusGroups, 
    selectedCategories
  ]);

  const filteredTraffic = useMemo(() => {
    let result = trafficLogs.filter(log => {
      const path = log.path || '';
      const method = (log.method || 'GET').toUpperCase();
      const statusGroup = getStatusGroup(log.statusCode);
      const category = categorizePath(path);

      // 0. Device ID and Embed Only filters
      if (selectedDeviceIdFilter && log.deviceId !== selectedDeviceIdFilter) {
        return false;
      }
      if (embedOnlyFilter && !log.isEmbed && !(log.path && log.path.includes('/embed')) && !(log.referer && log.referer.includes('/embed'))) {
        return false;
      }

      // 1. Noise reduction filters (Hide Heartbeat & Hide Log)
      if (hideHeartbeat && path.includes('/api/heartbeat')) {
        return false;
      }
      if (hideLog && path.includes('/api/log')) {
        return false;
      }

      // 2. Errors only (4xx & 5xx)
      if (errorsOnly && log.statusCode < 400) {
        return false;
      }

      // 3. Slow requests only (> 200ms)
      if (slowOnly && (log.latencyMs || 0) < 200) {
        return false;
      }

      // 4. Third-Party Provider specific filter
      if (selectedProvider !== 'all') {
        const svc = getThirdPartyService(path).toLowerCase();
        if (selectedProvider === 'vlr' && !svc.includes('vlr')) return false;
        if (selectedProvider === 'trakt' && !svc.includes('trakt')) return false;
        if (selectedProvider === 'tmdb' && !svc.includes('tmdb')) return false;
        if (selectedProvider === 'opensubtitles' && !svc.includes('opensubtitles')) return false;
      }

      // 5. Granular Latency Filter
      const lat = log.latencyMs || 0;
      if (selectedLatencyFilter === 'fast' && lat >= 50) return false;
      if (selectedLatencyFilter === 'normal' && (lat < 50 || lat > 200)) return false;
      if (selectedLatencyFilter === 'slow' && (lat < 200 || lat > 1000)) return false;
      if (selectedLatencyFilter === 'veryslow' && lat <= 1000) return false;

      // 6. Device & Browser Filter
      if (selectedDeviceFilter !== 'all' && (log.device || 'Desktop') !== selectedDeviceFilter) return false;
      if (selectedBrowserFilter !== 'all' && (log.browser || 'Unknown') !== selectedBrowserFilter) return false;

      // 7. Payload Size Filter
      const b = log.bytes || 0;
      if (trafficPayloadFilter === 'small' && b >= 10240) return false;
      if (trafficPayloadFilter === 'medium' && (b < 10240 || b > 1048576)) return false;
      if (trafficPayloadFilter === 'large' && b <= 1048576) return false;

      // 8. Multi-Select Criteria (Method, Status, Category)
      if (filterMode === 'include') {
        if (!selectedMethods.includes(method)) return false;
        if (!selectedStatusGroups.includes(statusGroup)) return false;
        if (!selectedCategories.includes(category)) return false;
      } else {
        if (selectedMethods.length > 0 && selectedMethods.includes(method)) return false;
        if (selectedStatusGroups.length > 0 && selectedStatusGroups.includes(statusGroup)) return false;
        if (selectedCategories.length > 0 && selectedCategories.includes(category)) return false;
      }

      // 9. Search query with negation support ('!' prefix excludes)
      if (trafficSearchQuery.trim()) {
        const tokens = trafficSearchQuery.trim().toLowerCase().split(/\s+/);
        const searchTarget = `${path} ${method} ${log.ip || ''} ${log.browser || ''} ${log.statusCode} ${log.os || ''} ${log.device || ''} ${log.deviceId || ''} ${log.referer || ''} ${getThirdPartyService(path)}`.toLowerCase();

        for (const token of tokens) {
          if (token.startsWith('!')) {
            const neg = token.slice(1);
            if (neg && searchTarget.includes(neg)) {
              return false;
            }
          } else {
            if (!searchTarget.includes(token)) {
              return false;
            }
          }
        }
      }

      return true;
    });

    // Sort order
    if (trafficSortOrder === 'newest') {
      result.sort((a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime());
    } else if (trafficSortOrder === 'oldest') {
      result.sort((a, b) => new Date(a.timestamp).getTime() - new Date(b.timestamp).getTime());
    } else if (trafficSortOrder === 'slowest') {
      result.sort((a, b) => (b.latencyMs || 0) - (a.latencyMs || 0));
    } else if (trafficSortOrder === 'fastest') {
      result.sort((a, b) => (a.latencyMs || 0) - (b.latencyMs || 0));
    } else if (trafficSortOrder === 'largest') {
      result.sort((a, b) => (b.bytes || 0) - (a.bytes || 0));
    }

    return result;
  }, [
    trafficLogs, 
    hideHeartbeat, 
    hideLog, 
    errorsOnly, 
    slowOnly, 
    embedOnlyFilter,
    selectedDeviceIdFilter,
    selectedProvider,
    selectedLatencyFilter,
    selectedDeviceFilter,
    selectedBrowserFilter,
    trafficPayloadFilter,
    selectedMethods, 
    selectedStatusGroups, 
    selectedCategories, 
    filterMode, 
    trafficSearchQuery,
    trafficSortOrder
  ]);
  const normalizedTrafficRows = useMemo(() => {
    return filteredTraffic.map((l: any) => ({
      id: String(l.id || `${l.timestamp}-${Math.random()}`),
      method: l.method || 'GET',
      path: l.path || '/',
      status: l.statusCode || l.status || 200,
      latencyMs: l.latencyMs || l.latency_ms || 0,
      bytes: l.bytes || l.bytes_transferred || 0,
      ip: l.ip || '127.0.0.1',
      country: l.country || l.geo?.country,
      source: l.isEmbed ? 'Embed' : l.path?.startsWith('/api/') ? 'API' : /\.[a-z0-9]{2,5}$/i.test(l.path) ? 'Asset' : 'Website',
      referer: l.referer,
      city: l.city || l.geo?.city,
      timestamp: typeof l.timestamp === 'number' ? new Date(l.timestamp).toISOString() : (l.timestamp || new Date().toISOString()),
      userAgent: l.userAgent || `${l.browser || ''} ${l.os || ''}`.trim() || undefined,
      headers: l.headers,
      body: l.body
    }));
  }, [filteredTraffic]);


  const filteredActiveUsers = useMemo(() => {
    if (!overview?.activeUsers) return [];
    if (!userSearchQuery.trim()) return overview.activeUsers;
    const q = userSearchQuery.toLowerCase();
    return overview.activeUsers.filter(u => 
      u.profileName.toLowerCase().includes(q) || 
      u.ip.includes(q) || 
      u.sessionId.includes(q) || 
      (u.browser || '').toLowerCase().includes(q) ||
      (u.currentPath || '').toLowerCase().includes(q)
    );
  }, [overview?.activeUsers, userSearchQuery]);

  const activeTimelineData = useMemo(() => {
    return analytics?.activityData || analytics?.hourlyData || [];
  }, [analytics]);

  const maxTimelineRequests = useMemo(() => {
    if (!activeTimelineData || activeTimelineData.length === 0) return 10;
    const maxVal = Math.max(...activeTimelineData.map(h => h.requests));
    return maxVal > 0 ? maxVal : 10;
  }, [activeTimelineData]);

  const maxHourlyRequests = maxTimelineRequests;

  const maxTimeBucketCount = useMemo(() => {
    if (!analytics?.timeSpentBuckets) return 1;
    const maxVal = Math.max(...analytics.timeSpentBuckets.map(b => b.count));
    return maxVal > 0 ? maxVal : 1;
  }, [analytics]);

  // LiveChart data feeds for the Overview Dashboard
  const liveTrafficChartData = useMemo(() => {
    if (!activeTimelineData || activeTimelineData.length === 0) {
      return [
        { label: '00:00', requests: 0, bandwidthKb: 0, thirdParty: 0 },
        { label: '06:00', requests: 0, bandwidthKb: 0, thirdParty: 0 },
        { label: '12:00', requests: 0, bandwidthKb: 0, thirdParty: 0 },
        { label: '18:00', requests: 0, bandwidthKb: 0, thirdParty: 0 },
        { label: '23:59', requests: 0, bandwidthKb: 0, thirdParty: 0 }
      ];
    }
    return activeTimelineData.map(item => ({
      label: item.label || '00:00',
      requests: item.requests || 0,
      bandwidthKb: Math.round((item.bytes || 0) / 1024),
      thirdParty: item.thirdPartyRequests || 0
    }));
  }, [activeTimelineData]);

  const trafficChartSeries = useMemo(() => [
    { key: 'requests', label: 'HTTP Transactions', colorVar: 'var(--accent)', unit: 'req' },
    { key: 'bandwidthKb', label: 'Bandwidth Volume', colorVar: 'var(--accent)', unit: 'KB' },
    { key: 'thirdParty', label: '3rd Party API Calls', colorVar: '#ec4899', unit: 'req' }
  ], []);

  const systemHealthChartData = useMemo(() => {
    if (!trafficLogs || trafficLogs.length === 0) {
      return [
        { label: '10m ago', latency: 0, p95Latency: 0, errorRate: 0 },
        { label: '8m ago', latency: 0, p95Latency: 0, errorRate: 0 },
        { label: '6m ago', latency: 0, p95Latency: 0, errorRate: 0 },
        { label: '4m ago', latency: 0, p95Latency: 0, errorRate: 0 },
        { label: '2m ago', latency: 0, p95Latency: 0, errorRate: 0 },
        { label: 'Now', latency: 0, p95Latency: 0, errorRate: 0 }
      ];
    }
    const sliceCount = 6;
    const sliceSize = Math.max(1, Math.ceil(trafficLogs.length / sliceCount));
    const slices = [];
    for (let i = sliceCount - 1; i >= 0; i--) {
      const sliceLogs = trafficLogs.slice(i * sliceSize, (i + 1) * sliceSize);
      const lats = sliceLogs.map(l => l.latencyMs || (l as any).durationMs || 15).sort((a, b) => a - b);
      const avgLat = lats.length > 0 ? Math.round(lats.reduce((a, b) => a + b, 0) / lats.length) : 0;
      const p95Lat = lats.length > 0 ? lats[Math.floor(lats.length * 0.95)] || avgLat : avgLat;
      const errors = sliceLogs.filter(l => (l.statusCode || 200) >= 400).length;
      const errRate = sliceLogs.length > 0 ? Math.round((errors / sliceLogs.length) * 100) : 0;
      slices.push({
        label: i === 0 ? 'Now' : `${i * 2}m ago`,
        latency: avgLat,
        p95Latency: p95Lat,
        errorRate: errRate
      });
    }
    return slices;
  }, [trafficLogs]);

  const healthChartSeries = useMemo(() => [
    { key: 'latency', label: 'Average Latency', colorVar: 'var(--success)', unit: 'ms' },
    { key: 'p95Latency', label: 'P95 Latency', colorVar: 'var(--warning)', unit: 'ms' },
    { key: 'errorRate', label: 'Error Rate', colorVar: 'var(--danger)', unit: '%' }
  ], []);

  // Loading state while checking token
  if (isAuthenticated === null) {
    return (
      <div className="va" data-mode={themeMode} role="status" style={{
        minHeight: '100dvh',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        flexDirection: 'column',
        gap: '12px',
        color: 'var(--text-muted)'
      }}>
        <RefreshCw size={24} className="animate-spin" color="var(--accent-color)" />
        <span style={{ fontSize: '0.85rem' }}>Checking access…</span>
      </div>
    );
  }

  // =========================================================================
  // LOGIN SCREEN (UNAUTHENTICATED)
  // =========================================================================
  if (isAuthenticated === false) {
    return (
      <div className="va va-login" data-mode={themeMode} style={{
        minHeight: '100dvh',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: '1.5rem',
        color: 'var(--text-primary)'
      }}>
        <div className="va-panel" style={{width: '100%', maxWidth: '400px', padding: '2.25rem 2rem', display: 'flex', flexDirection: 'column', alignItems: 'center'}}>
          <Brand/>
          <h2 style={{ margin: '0 0 6px', fontSize: '1.35rem', fontWeight: 700, letterSpacing: '-0.02em', textAlign: 'center' }}>
            Valor Admin
          </h2>
          <p style={{ margin: '0 0 1.5rem', color: 'var(--text-muted)', fontSize: '0.82rem', textAlign: 'center' }}>
            Sign in to manage your platform
          </p>

          {loginError && (
            <div style={{
              width: '100%',
              backgroundColor: 'rgba(239, 68, 68, 0.12)',
              border: '1px solid rgba(239, 68, 68, 0.25)',
              borderRadius: '8px',
              padding: '10px 12px',
              color: 'var(--danger)',
              fontSize: '0.8rem',
              display: 'flex',
              alignItems: 'center',
              gap: '8px',
              marginBottom: '1.25rem',
              boxSizing: 'border-box'
            }}>
              <AlertCircle size={15} style={{ flexShrink: 0 }} />
              <span>{loginError}</span>
            </div>
          )}

          <form onSubmit={handleLogin} style={{ width: '100%', display: 'flex', flexDirection: 'column', gap: '1rem' }}>
            <div>
              <label htmlFor="va-Username" style={{ display: 'block', fontSize: '0.72rem', fontWeight: 600, color: 'var(--text-muted)', marginBottom: '5px', textTransform: 'uppercase', letterSpacing: '0.04em' }}>
                Username
              </label>
              <div style={{ position: 'relative' }}>
                <input id="va-Username"
                  type="text"
                  value={loginUser}
                  onChange={(e) => setLoginUser(e.target.value)}
                  placeholder="admin"
                  required
                  style={{
                    width: '100%',
                    padding: '10px 14px 10px 38px',
                    borderRadius: '8px',
                    border: '1px solid var(--border-color)',
                    backgroundColor: 'var(--surface-2)',
                    color: 'var(--text-primary)',
                    fontSize: '0.88rem',
                    outline: 'none',
                    boxSizing: 'border-box'
                  }}
                />
                <Users size={15} color="var(--text-muted)" style={{ position: 'absolute', left: '12px', top: '50%', transform: 'translateY(-50%)' }} />
              </div>
            </div>

            <div>
              <label htmlFor="va-Password" style={{ display: 'block', fontSize: '0.72rem', fontWeight: 600, color: 'var(--text-muted)', marginBottom: '5px', textTransform: 'uppercase', letterSpacing: '0.04em' }}>
                Password
              </label>
              <div style={{ position: 'relative' }}>
                <input id="va-Password"
                  type={showPassword ? 'text' : 'password'}
                  value={loginPass}
                  onChange={(e) => setLoginPass(e.target.value)}
                  placeholder="••••••••"
                  required
                  autoFocus
                  style={{
                    width: '100%',
                    padding: '10px 38px 10px 38px',
                    borderRadius: '8px',
                    border: '1px solid var(--border-color)',
                    backgroundColor: 'var(--surface-2)',
                    color: 'var(--text-primary)',
                    fontSize: '0.88rem',
                    outline: 'none',
                    boxSizing: 'border-box'
                  }}
                />
                <Lock size={15} color="var(--text-muted)" style={{ position: 'absolute', left: '12px', top: '50%', transform: 'translateY(-50%)' }} />
                <button
                  type="button"
                  aria-label={showPassword ? "Hide password" : "Show password"} onClick={() => setShowPassword(prev => !prev)}
                  style={{
                    position: 'absolute',
                    right: '10px',
                    top: '50%',
                    transform: 'translateY(-50%)',
                    background: 'none',
                    border: 'none',
                    color: 'var(--text-muted)',
                    cursor: 'pointer',
                    padding: '4px'
                  }}
                >
                  {showPassword ? <EyeOff size={15} /> : <Eye size={15} />}
                </button>
              </div>
            </div>

            <button data-variant="primary"
              type="submit"
              disabled={loginSubmitting}
              className="va-btn" style={{width: '100%', marginTop: '0.5rem'}}
            >
              {loginSubmitting ? (
                <>
                  <RefreshCw size={15} className="animate-spin" />
                  <span>Signing In...</span>
                </>
              ) : (
                <>
                  <Key size={15} />
                  <span>Sign In</span>
                </>
              )}
            </button>
          </form>

          <a
            href="/"
            style={{
              marginTop: '1.5rem',
              color: 'var(--text-muted)',
              fontSize: '0.78rem',
              textDecoration: 'none',
              display: 'inline-flex',
              alignItems: 'center',
              gap: '6px',
              transition: 'color 0.15s'
            }}
          >
            <ArrowLeft size={13} />
            <span>Return to Valor Player</span>
          </a>
        </div>
      </div>
    );
  }

  // =========================================================================
  // AUTHENTICATED DASHBOARD
  // =========================================================================
  const toggleTheme = () => {
    const next = themeMode === 'dark' ? 'light' : 'dark';
    setThemeMode(next);
    localStorage.setItem('valor.admin.theme', next);
  };

  const navTabs = [
    { id: 'overview', label: 'Overview', icon: BarChart3, group: 'CORE MONITORING' },
    { id: 'reports', label: 'Activity reports', icon: Activity, group: 'CORE MONITORING' },
    { id: 'traffic', label: 'Traffic feed', icon: Radio, group: 'CORE MONITORING', badge: isStreamPaused ? 'Paused' : connectionState === 'live' ? '● Live' : 'Offline' },
    { id: 'devices', label: 'Visitors & devices', icon: Laptop, group: 'CORE MONITORING', badge: totalDevicesCount || devicesList.length ? `${totalDevicesCount || devicesList.length}` : undefined },
    { id: 'sessions', label: 'Sessions', icon: Users, group: 'CORE MONITORING', badge: overview?.activeUsersCount ? `${overview.activeUsersCount} live` : undefined },
    
    { id: 'alerts', label: 'Alerts & rules', icon: AlertTriangle, group: 'PLATFORM OPERATIONS', badge: unreadAlertsCount ? `${unreadAlertsCount} new` : undefined, badgeColor: 'var(--danger)' },
    { id: 'security', label: 'Access control', icon: Lock, group: 'PLATFORM OPERATIONS', badge: blockList.length ? `${blockList.length} blk` : undefined },
    { id: 'playback', label: 'Playback quality', icon: Film, group: 'PLATFORM OPERATIONS' },
    { id: 'content', label: 'Content insights', icon: TrendingUp, group: 'PLATFORM OPERATIONS' },
    { id: 'geo', label: 'Audience & locations', icon: Globe, group: 'PLATFORM OPERATIONS' },
    { id: 'errors', label: 'Error tracking', icon: AlertCircle, group: 'PLATFORM OPERATIONS', badge: errorGroups.filter(e => e.status === 'active').length ? `${errorGroups.filter(e => e.status === 'active').length}` : undefined },
    { id: 'infra', label: 'Infrastructure', icon: Server, group: 'PLATFORM OPERATIONS' },

    { id: 'proxy', label: 'Reverse proxy', icon: Server, group: 'SYSTEM & INTEGRATIONS' },
    { id: 'thirdparty', label: 'External APIs', icon: Zap, group: 'SYSTEM & INTEGRATIONS' },
    { id: 'embeds', label: 'Embed providers', icon: Film, group: 'SYSTEM & INTEGRATIONS' },
    { id: 'webhooks', label: 'Webhooks', icon: Send, group: 'SYSTEM & INTEGRATIONS' },
    { id: 'users', label: 'Registered accounts', icon: Database, group: 'SYSTEM & INTEGRATIONS' },
    { id: 'audit', label: 'Audit log', icon: Shield, group: 'SYSTEM & INTEGRATIONS' },
    { id: 'system', label: 'Platform settings', icon: SlidersHorizontal, group: 'SYSTEM & INTEGRATIONS' }
  ];

  return (
    <div className="va va-app" data-compact={compact} data-mode={themeMode} style={{
      display: 'flex',
      minHeight: '100dvh',
      background: 'var(--bg)',
      color: 'var(--text-1)',
      fontFamily: 'var(--font-ui, Inter, sans-serif)'
    }}>
      {toastMessage && <div role="status" className="va-feedback">{toastMessage}</div>}
      {/* Toast Notification Container */}
      <EventToastContainer
        toasts={toasts}
        onDismiss={id => setToasts(t => t.filter(x => x.id !== id))}
        onAcknowledge={handleAckAlert}
      />

      {/* Command Palette Modal (Ctrl+K) */}
      <CommandPalette
        isOpen={commandPaletteOpen}
        onClose={() => setCommandPaletteOpen(false)}
        onNavigateTab={t => setActiveTab(t as any)}
        devices={devicesList}
        sessions={overview?.activeUsers || []}
        onSignOutEverywhere={handleSignOutEverywhere}
      />

      {/* Inbound Webhook Info Modal */}
      <InboundWebhookModal
        token={adminToken || ''}
        isOpen={inboundModalOpen}
        onClose={() => setInboundModalOpen(false)}
      />

      {menuOpen && <button className="va-shade" aria-label="Close navigation" onClick={() => setMenuOpen(false)} />}
      <aside id="va-sidebar" className={menuOpen ? 'va-open' : ''} aria-label="Administration">
        <div className="va-brand"><Brand/><strong>Valor</strong><small>Admin</small>
          <IconButton className="va-menu" title="Close navigation" onClick={()=>setMenuOpen(false)}><X/></IconButton>
        </div>
        <nav aria-label="Workspace">
          {Object.entries({'CORE MONITORING':'Monitoring','PLATFORM OPERATIONS':'Operations','SYSTEM & INTEGRATIONS':'Configuration'}).map(([group,label])=>
            <section key={group} aria-label={label}>
              <h2>{label}</h2>
              {navTabs.filter(tab=>tab.group===group).map(({id,label,icon:Icon,badge})=>
                <button key={id} aria-current={activeTab===id?'page':undefined} aria-label={label} title={label}
                  onClick={()=>{setActiveTab(id as typeof activeTab);setMenuOpen(false)}}>
                  <Icon size={16}/><span>{label}</span>{badge && <small>{badge}</small>}
                </button>)}
            </section>)}
        </nav>
        <a href="/" title="Return to player"><ArrowLeft size={16}/><span>Return to player</span></a>
      </aside>
      <div className="va-body" inert={menuOpen}>
        <header>
          <IconButton className="va-collapse" title={compact?'Expand navigation':'Collapse navigation'}
            aria-controls="va-sidebar" aria-expanded={!compact}
            onClick={()=>{localStorage.setItem('valor.admin.compact',compact?'0':'1');setCompact(!compact)}}><PanelLeft/></IconButton>
          <button ref={menuTrigger} className="va-menu va-btn" aria-label="Open navigation" aria-expanded={menuOpen} aria-controls="va-sidebar" onClick={()=>setMenuOpen(true)}><Menu/></button>
          <Button className="va-search" title="Search commands" aria-label="Search commands" onClick={()=>setCommandPaletteOpen(true)}>
            <Search/><span>Search workspace</span><kbd>⌘ K</kbd>
          </Button>
          <div className="va-tools">
            <ConnectionStatus
              status={connectionState}
              reconnectAttempt={reconnectAttempt}
              nextRetrySeconds={nextRetrySeconds}
              missedEventsApplied={missedEventsApplied}
              isCatchingUp={isCatchingUp}
              onManualReconnect={manualReconnect}
            />

            <IconButton title="Inbound webhook documentation" onClick={()=>setInboundModalOpen(true)}><Webhook/></IconButton>
            <NotificationCenter
              alerts={activeAlerts}
              unreadCount={unreadAlertsCount}
              isOpen={notificationsOpen}
              onToggle={() => setNotificationsOpen(prev => !prev)}
              onAcknowledge={handleAckAlert}
              onSnooze={handleSnoozeAlert}
              onMarkAllAsRead={handleMarkAllAlertsRead}
            />

            <IconButton title={themeMode==='dark'?'Switch to light mode':'Switch to dark mode'} onClick={toggleTheme}>
              {themeMode==='dark'?<Sun/>:<Moon/>}
            </IconButton>
            <IconButton title="Sign out" onClick={handleLogout}><LogOut/></IconButton>
          </div>
        </header>
        <main key={activeTab}>
          <div className="va-title">
            <div><h1>{navTabs.find(t=>t.id===activeTab)?.label}</h1>
            <small><Shield size={13}/> Administrator · {adminCallerIp || 'Local'}</small></div>
            <Button disabled={refreshing} onClick={()=>fetchData(true)}><RefreshCw size={15}/>{refreshing?'Updating':'Refresh'}</Button>
          </div>
          {loading ? <AdminDashboardSkeleton/> : (<>
      {(activeTab === 'webhooks' || (activeTab === 'overview' && incoming.length > 0)) &&
        <section className="va-inbox">
          <p>Live logs · Server-Sent Events · {connectionState} · {webhooksList.filter(w => w.enabled).length} outbound endpoints enabled</p>
          <button onClick={() => setInboundModalOpen(true)}>Inbound API ↗</button>
          <strong>Incoming webhooks</strong>
          {!incoming.length && <p>No signed events in this session. Use Inbound API to run a local test.</p>}
          {incoming.slice(0, activeTab === 'overview' ? 1 : 20).map(e =>
            <p key={e.id}>{new Date(e.ts).toLocaleTimeString()} · {e.type} · {e.data.inboundEventId}</p>)}
        </section>}

      {/* ========================================================================= */}
      {['overview','geo','proxy'].includes(activeTab) && <Audience key={activeTab} mode={activeTab}
        token={adminToken!} live={connectionState} refresh={refreshing}
        navigate={navigateAudience} />}
      {activeTab === 'overview' && <button className="va-health" style={{width:'100%'}} onClick={()=>setActiveTab('infra')}>
        <Database size={18}/>Redis · {infraStatus.redis.status} <span>PostgreSQL · {infraStatus.postgres.status}</span><ArrowUpRight size={16}/>
      </button>}
      {activeTab === 'reports' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '1.75rem' }}>
          
          <div className="va-metrics">
            {[
              { label: 'Active users', value: overview?.activeUsersCount, icon: Users, tab: 'sessions' },
              { label: 'Unique visitors', value: overview?.totalVisitors, icon: Globe, tab: 'devices' },
              { label: 'Bandwidth', value: overview && formatBytes(overview.totalBytes), icon: Zap, tab: 'traffic' },
              { label: 'Requests', value: overview?.totalRequests, icon: Radio, tab: 'traffic' },
              { label: 'Avg. session', value: overview && formatDuration(overview.avgDurationSeconds), icon: Activity, tab: 'sessions' }
            ].map(({ label, value, icon: Icon, tab }) =>
              <button key={label} onClick={() => setActiveTab(tab as typeof activeTab)}>
                <Icon size={19}/><span>{label}</span><strong>{value?.toLocaleString() ?? '—'}</strong>
              </button>)}
          </div>
          <button className="va-health" onClick={() => setActiveTab('infra')}>
            <Database size={19}/> Redis · {infraStatus.redis.status ?? 'Unknown'}
            <span>{infraStatus.redis.totalKeys ?? '—'} keys</span>
            <span>{infraStatus.redis.hitRatioPct ?? '—'}% hit rate</span>
            <span>PostgreSQL · {infraStatus.postgres.status ?? 'Unknown'}</span>
            <ArrowUpRight size={18}/>
          </button>

          {/* Charts Row */}
          <div style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 460px), 1fr))',
            gap: '1.25rem'
          }}>
            {/* Chart 1: Multi-Timeframe Activity & Volume Chart */}
            <div className="va-panel" style={{display: 'flex', flexDirection: 'column', gap: '12px'}}>
              {/* Header with Title and Timeframe Selector */}
              <div style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                flexWrap: 'wrap',
                gap: '10px'
              }}>
                <div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                    <h3 style={{ margin: 0, fontSize: '0.98rem', fontWeight: 600 }}>Activity Timeline</h3>
                    <span style={{
                      padding: '2px 7px',
                      borderRadius: '10px',
                      backgroundColor: 'rgba(56, 189, 248, 0.1)',
                      color: 'var(--accent-color)',
                      fontSize: '0.68rem',
                      fontWeight: 600
                    }}>
                      {activityTimeframe === 'day' ? 'Today (24 Hours)' :
                       activityTimeframe === 'custom_day' ? `Day: ${selectedActivityDate}` :
                       activityTimeframe === 'week' ? 'Past 7 Days' :
                       activityTimeframe === 'month' ? 'Past 30 Days' : 'Past 12 Months'}
                    </span>
                  </div>
                  <span style={{ fontSize: '0.72rem', color: 'var(--text-muted)' }}>
                    HTTP request volume, bandwidth & 3rd party API calls over time
                  </span>
                </div>

                {/* Timeframe Toggle Buttons */}
                <div style={{
                  display: 'flex',
                  backgroundColor: 'var(--surface-2)',
                  padding: '3px',
                  borderRadius: '7px',
                  border: '1px solid var(--border-color)',
                  gap: '2px'
                }}>
                  {[
                    { id: 'day', label: 'Today (24h)' },
                    { id: 'week', label: 'Week (7d)' },
                    { id: 'month', label: 'Month (30d)' },
                    { id: 'year', label: 'Months' },
                    { id: 'custom_day', label: 'Any Day ' }
                  ].map(tf => {
                    const isSelected = activityTimeframe === tf.id;
                    return (
                      <button
                        key={tf.id}
                        onClick={() => handleTimeframeChange(tf.id as any)}
                        style={{
                          backgroundColor: isSelected ? 'var(--accent-color)' : 'transparent',
                          color: isSelected ? '#000' : 'var(--text-muted)',
                          border: 'none',
                          borderRadius: '5px',
                          padding: '4px 9px',
                          fontSize: '0.72rem',
                          fontWeight: isSelected ? 700 : 500,
                          cursor: 'pointer',
                          transition: 'background-color var(--speed)'
                        }}
                      >
                        {tf.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Date Picker Bar & Active Days Quick Selector */}
              <div style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                flexWrap: 'wrap',
                gap: '8px',
                padding: '7px 10px',
                backgroundColor: 'var(--surface-2)',
                borderRadius: '8px',
                border: '1px solid var(--border)'
              }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '5px', fontSize: '0.72rem', color: 'var(--text-muted)', fontWeight: 600 }}>
                    <Calendar size={13} color="var(--accent)" />
                    <span>Select Specific Day:</span>
                  </div>
                  <input
                    type="date"
                    value={selectedActivityDate}
                    max={new Date().toISOString().slice(0, 10)}
                    onChange={(e) => handleActivityDateChange(e.target.value)}
                    style={{
                      padding: '3px 8px',
                      borderRadius: '5px',
                      border: '1px solid var(--border-color)',
                      backgroundColor: 'var(--surface-2)',
                      color: 'var(--text-primary)',
                      fontSize: '0.72rem',
                      outline: 'none',
                      cursor: 'pointer'
                    }}
                  />
                  {analytics?.availableDates && analytics.availableDates.length > 0 && (
                    <div style={{ display: 'flex', alignItems: 'center', gap: '4px', marginLeft: '4px', flexWrap: 'wrap' }}>
                      <span style={{ fontSize: '0.68rem', color: 'var(--text-muted)' }}>Active:</span>
                      {analytics.availableDates.slice(0, 4).map(d => (
                        <button
                          key={d.day}
                          onClick={() => handleActivityDateChange(d.day)}
                          style={{
                            padding: '2px 6px',
                            borderRadius: '4px',
                            backgroundColor: selectedActivityDate === d.day && activityTimeframe === 'custom_day' ? 'rgba(56, 189, 248, 0.2)' : 'rgba(255, 255, 255, 0.04)',
                            border: selectedActivityDate === d.day && activityTimeframe === 'custom_day' ? '1px solid rgba(56, 189, 248, 0.4)' : '1px solid rgba(255, 255, 255, 0.06)',
                            color: selectedActivityDate === d.day && activityTimeframe === 'custom_day' ? 'var(--accent)' : 'var(--text-muted)',
                            fontSize: '0.67rem',
                            cursor: 'pointer',
                            fontWeight: 600
                          }}
                          title={`${d.count} total requests, ${d.third_party_count} 3rd party`}
                        >
                          {d.day.slice(5)} ({d.count})
                        </button>
                      ))}
                    </div>
                  )}
                </div>

                {/* Legend */}
                <div style={{ display: 'flex', alignItems: 'center', gap: '12px', fontSize: '0.7rem' }}>
                  <span style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
                    <span style={{ width: '8px', height: '8px', backgroundColor: 'var(--accent)', borderRadius: '2px' }} />
                    <span style={{ color: 'var(--text-muted)' }}>Total / Internal</span>
                  </span>
                  <span style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
                    <span style={{ width: '8px', height: '8px', backgroundColor: '#ec4899', borderRadius: '2px' }} />
                    <span style={{ color: '#ec4899', fontWeight: 600 }}>3rd Party (VLR, etc.)</span>
                  </span>
                </div>
              </div>

              {/* Period Summary KPI Strip */}
              <div style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 130px), 1fr))',
                gap: '8px',
                padding: '8px 10px',
                backgroundColor: 'var(--surface-2)',
                borderRadius: '8px'
              }}>
                <div>
                  <div style={{ fontSize: '0.65rem', color: 'var(--text-muted)', textTransform: 'uppercase' }}>Period Requests</div>
                  <div style={{ fontSize: '1.05rem', fontWeight: 700, color: 'var(--text-primary)' }}>
                    {analytics?.timeframeSummary?.totalRequests?.toLocaleString() ?? 0}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: '0.65rem', color: 'var(--text-muted)', textTransform: 'uppercase' }}>3rd Party Calls</div>
                  <div style={{ fontSize: '1.05rem', fontWeight: 700, color: '#ec4899', display: 'flex', alignItems: 'center', gap: '4px' }}>
                    {analytics?.timeframeSummary?.thirdPartyRequests?.toLocaleString() ?? 0}
                    <span style={{ fontSize: '0.68rem', opacity: 0.8 }}>({analytics?.timeframeSummary?.thirdPartyRatio || '0%'})</span>
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: '0.65rem', color: 'var(--text-muted)', textTransform: 'uppercase' }}>Period Bandwidth</div>
                  <div style={{ fontSize: '1.05rem', fontWeight: 700, color: 'var(--accent)' }}>
                    {formatBytes(analytics?.timeframeSummary?.totalBytes ?? 0)}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: '0.65rem', color: 'var(--text-muted)', textTransform: 'uppercase' }}>Peak Activity</div>
                  <div style={{ fontSize: '1.05rem', fontWeight: 700, color: 'var(--warning)' }}>
                    {analytics?.timeframeSummary?.peakActivity?.label || 'None'}
                    <span style={{ fontSize: '0.68rem', color: 'var(--text-muted)', marginLeft: '3px' }}>
                      ({analytics?.timeframeSummary?.peakActivity?.requests || 0})
                    </span>
                  </div>
                </div>
              </div>

              {/* Bar Chart Container */}
              <div style={{ height: '210px', display: 'flex', alignItems: 'flex-end', gap: activeTimelineData.length > 20 ? '4px' : '8px', paddingBottom: '22px', position: 'relative' }}>
                {activeTimelineData && activeTimelineData.length > 0 ? (
                  activeTimelineData.map((item, idx) => {
                    const totalReqs = item.requests || 0;
                    const tpReqs = item.thirdPartyRequests || 0;
                    const nonTpReqs = Math.max(0, totalReqs - tpReqs);

                    const heightPercent = totalReqs > 0 ? Math.max(6, Math.min(100, Math.round((totalReqs / maxTimelineRequests) * 100))) : 0;
                    const tpSharePercent = totalReqs > 0 ? (tpReqs / totalReqs) : 0;

                    const tooltipText = `${item.label} (${item.sublabel || item.date || ''}):\n• Total Requests: ${totalReqs}\n• 3rd Party APIs: ${tpReqs}\n• Bandwidth: ${formatBytes(item.bytes)}\n• Visitors: ${item.activeUsers}`;

                    return (
                      <div key={idx} style={{
                        flex: 1,
                        display: 'flex',
                        flexDirection: 'column',
                        alignItems: 'center',
                        height: '100%',
                        justifyContent: 'flex-end',
                        position: 'relative'
                      }}>
                        {totalReqs > 0 ? (
                          <div 
                            title={tooltipText}
                            style={{
                              width: '100%',
                              maxWidth: activeTimelineData.length > 24 ? '18px' : '32px',
                              height: `${heightPercent}%`,
                              borderRadius: '3px 3px 0 0',
                              transition: 'height 0.3s ease',
                              cursor: 'pointer',
                              position: 'relative',
                              display: 'flex',
                              flexDirection: 'column',
                              overflow: 'hidden'
                            }}
                          >
                            {/* 3rd Party portion (pink/magenta) */}
                            {tpReqs > 0 && (
                              <div style={{
                                width: '100%',
                                height: `${Math.round(tpSharePercent * 100)}%`,
                                backgroundColor: '#ec4899',
                                borderBottom: nonTpReqs > 0 ? '1px solid rgba(0,0,0,0.3)' : 'none'
                              }} />
                            )}
                            {/* Internal portion (cyan) */}
                            {nonTpReqs > 0 && (
                              <div style={{
                                width: '100%',
                                flex: 1,
                                background: 'var(--series)'
                              }} />
                            )}

                            {totalReqs > 0 && activeTimelineData.length <= 24 && (
                              <span style={{
                                position: 'absolute',
                                top: '-18px',
                                left: '50%',
                                transform: 'translateX(-50%)',
                                fontSize: '0.62rem',
                                color: 'var(--text-muted)',
                                fontWeight: 700
                              }}>
                                {totalReqs}
                              </span>
                            )}
                          </div>
                        ) : (
                          <div style={{
                            width: '100%',
                            maxWidth: '12px',
                            height: '3px',
                            backgroundColor: 'var(--surface-2)',
                            borderRadius: '2px'
                          }} />
                        )}

                        <span style={{
                          position: 'absolute',
                          bottom: '0',
                          fontSize: activeTimelineData.length > 20 ? '0.58rem' : '0.65rem',
                          color: 'var(--text-muted)',
                          whiteSpace: 'nowrap'
                        }}>
                          {activeTimelineData.length > 24 && idx % 2 !== 0 ? '' : item.label}
                        </span>
                      </div>
                    );
                  })
                ) : (
                  <div style={{ width: '100%', textAlign: 'center', alignSelf: 'center', color: 'var(--text-muted)', fontSize: '0.8rem' }}>
                    Collecting activity telemetry for selected timeframe...
                  </div>
                )}
              </div>
            </div>

            {/* Chart 2: Time Spent Distribution */}
            <div className="va-panel" style={{display: 'flex', flexDirection: 'column'}}>
              <div style={{ marginBottom: '1.25rem' }}>
                <h3 style={{ margin: 0, fontSize: '0.95rem', fontWeight: 600 }}>Time Spent Distribution</h3>
                <span style={{ fontSize: '0.72rem', color: 'var(--text-muted)' }}>Session engagement duration buckets</span>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: '12px', flex: 1, justifyContent: 'center' }}>
                {analytics?.timeSpentBuckets && analytics.timeSpentBuckets.map((bucket, i) => {
                  const widthPercent = Math.max(3, Math.min(100, Math.round((bucket.count / maxTimeBucketCount) * 100)));
                  const colors = ['var(--accent)', '#818cf8', 'var(--accent)', '#ec4899', '#f43f5e', 'var(--success)'];
                  const color = colors[i % colors.length];
                  return (
                    <div key={bucket.label} style={{ display: 'flex', flexDirection: 'column', gap: '4px' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: '0.75rem' }}>
                        <span style={{ fontWeight: 500 }}>{bucket.label} ({bucket.range})</span>
                        <span style={{ color: 'var(--text-muted)' }}>{bucket.count} user{bucket.count === 1 ? '' : 's'}</span>
                      </div>
                      <div style={{
                        height: '7px',
                        backgroundColor: 'var(--surface-2)',
                        borderRadius: '4px',
                        overflow: 'hidden'
                      }}>
                        <div style={{
                          width: `${widthPercent}%`,
                          height: '100%',
                          backgroundColor: color,
                          borderRadius: '4px',
                          transition: 'width 0.3s ease'
                        }} />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>

          {/* Client Breakdown Row (Browser & OS & Devices) */}
          <div style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 300px), 1fr))',
            gap: '1.25rem'
          }}>
            {/* Browsers */}
            <div className="va-panel">
              <h4 style={{ margin: '0 0 0.85rem', fontSize: '0.88rem', fontWeight: 600, display: 'flex', alignItems: 'center', gap: '8px' }}>
                <Globe size={15} color="var(--accent)" />
                Browsers
              </h4>
              <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
                {analytics?.browserBreakdown && analytics.browserBreakdown.length > 0 ? (
                  analytics.browserBreakdown.map((item) => (
                    <div key={item.name} style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontSize: '0.78rem' }}>
                      <span style={{ fontWeight: 500 }}>{item.name}</span>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '8px', width: '55%' }}>
                        <div style={{ flex: 1, height: '5px', backgroundColor: 'var(--surface-2)', borderRadius: '3px', overflow: 'hidden' }}>
                          <div style={{ width: `${item.percentage}%`, height: '100%', backgroundColor: 'var(--accent)' }} />
                        </div>
                        <span style={{ minWidth: '35px', textAlign: 'right', color: 'var(--text-muted)', fontSize: '0.72rem' }}>
                          {item.percentage}%
                        </span>
                      </div>
                    </div>
                  ))
                ) : (
                  <div style={{ color: 'var(--text-muted)', fontSize: '0.75rem' }}>No data</div>
                )}
              </div>
            </div>

            {/* Operating Systems */}
            <div className="va-panel">
              <h4 style={{ margin: '0 0 0.85rem', fontSize: '0.88rem', fontWeight: 600, display: 'flex', alignItems: 'center', gap: '8px' }}>
                <Cpu size={15} color="var(--accent)" />
                Operating Systems
              </h4>
              <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
                {analytics?.osBreakdown && analytics.osBreakdown.length > 0 ? (
                  analytics.osBreakdown.map((item) => (
                    <div key={item.name} style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontSize: '0.78rem' }}>
                      <span style={{ fontWeight: 500 }}>{item.name}</span>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '8px', width: '55%' }}>
                        <div style={{ flex: 1, height: '5px', backgroundColor: 'var(--surface-2)', borderRadius: '3px', overflow: 'hidden' }}>
                          <div style={{ width: `${item.percentage}%`, height: '100%', backgroundColor: 'var(--accent)' }} />
                        </div>
                        <span style={{ minWidth: '35px', textAlign: 'right', color: 'var(--text-muted)', fontSize: '0.72rem' }}>
                          {item.percentage}%
                        </span>
                      </div>
                    </div>
                  ))
                ) : (
                  <div style={{ color: 'var(--text-muted)', fontSize: '0.75rem' }}>No data</div>
                )}
              </div>
            </div>

            {/* Top Visited Routes */}
            <div className="va-panel">
              <h4 style={{ margin: '0 0 0.85rem', fontSize: '0.88rem', fontWeight: 600, display: 'flex', alignItems: 'center', gap: '8px' }}>
                <Monitor size={15} color="var(--success)" />
                Top Visited Paths
              </h4>
              <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
                {analytics?.topPaths && analytics.topPaths.length > 0 ? (
                  analytics.topPaths.slice(0, 5).map((p) => (
                    <div key={p.path} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: '0.78rem' }}>
                      <code style={{
                        padding: '2px 5px',
                        borderRadius: '4px',
                        backgroundColor: 'var(--surface-2)',
                        color: 'var(--accent-color)',
                        fontSize: '0.75rem'
                      }}>
                        {p.path}
                      </code>
                      <span style={{ color: 'var(--text-muted)', fontSize: '0.72rem', fontWeight: 600 }}>
                        {p.count} hits
                      </span>
                    </div>
                  ))
                ) : (
                  <div style={{ color: 'var(--text-muted)', fontSize: '0.75rem' }}>No records</div>
                )}
              </div>
            </div>
            {/* 3rd Party APIs Breakdown */}
            <div className="va-panel" style={{display: 'flex', flexDirection: 'column'}}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: '0.85rem' }}>
                <h4 style={{ margin: 0, fontSize: '0.88rem', fontWeight: 600, display: 'flex', alignItems: 'center', gap: '8px', color: '#ec4899' }}>
                  <Zap size={15} color="#ec4899" />
                  3rd Party Integrations
                </h4>
                <button
                  onClick={() => setActiveTab('thirdparty')}
                  style={{
                    fontSize: '0.7rem',
                    color: '#ec4899',
                    backgroundColor: 'rgba(236, 72, 153, 0.1)',
                    border: '1px solid rgba(236, 72, 153, 0.3)',
                    borderRadius: '4px',
                    padding: '2px 8px',
                    cursor: 'pointer',
                    fontWeight: 600,
                    transition: 'background-color var(--speed)'
                  }}
                >
                  View Details &rarr;
                </button>
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: '8px', flex: 1, justifyContent: 'center' }}>
                {analytics?.thirdPartyStats?.services && analytics.thirdPartyStats.services.length > 0 ? (
                  analytics.thirdPartyStats.services.map((svc) => (
                    <div key={svc.name || svc.service} style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontSize: '0.78rem' }}>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                        <span style={{ width: '6px', height: '6px', borderRadius: '50%', backgroundColor: '#ec4899' }} />
                        <span style={{ fontWeight: 600, color: 'var(--text-primary)' }}>{svc.name || svc.service}</span>
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                        <span style={{ fontSize: '0.74rem', color: '#ec4899', fontWeight: 700 }}>
                          {svc.requests.toLocaleString()} reqs
                        </span>
                        <span style={{ fontSize: '0.68rem', color: 'var(--text-muted)' }}>
                          ({formatBytes(svc.bytes)})
                        </span>
                      </div>
                    </div>
                  ))
                ) : (
                  <div style={{ color: 'var(--text-muted)', fontSize: '0.75rem', textAlign: 'center', padding: '8px 0' }}>
                    No 3rd party calls logged in this period
                  </div>
                )}
                {analytics?.thirdPartyStats?.totalRequests ? (
                  <div style={{ marginTop: '4px', paddingTop: '6px', borderTop: '1px solid rgba(255, 255, 255, 0.05)', display: 'flex', justifyContent: 'space-between', fontSize: '0.72rem', color: 'var(--text-muted)' }}>
                    <span>Total 3rd party share:</span>
                    <span style={{ color: '#ec4899', fontWeight: 700 }}>{analytics?.timeframeSummary?.thirdPartyRatio || '0%'}</span>
                  </div>
                ) : null}
              </div>
            </div>
          </div>

          {/* Live Telemetry & System Health Performance Graphs */}
          <div style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 460px), 1fr))',
            gap: '1.25rem'
          }}>
            <LiveChart
              title="Real-Time Traffic & Bandwidth Velocity Stream"
              series={trafficChartSeries}
              data={liveTrafficChartData}
              height={220}
              selectedRange={activityTimeframe === 'day' ? '24h' : activityTimeframe === 'week' ? '7d' : activityTimeframe === 'month' ? '30d' : 'Live'}
              rangeOptions={['Live', '24h', '7d', '30d']}
              onRangeChange={(r) => {
                if (r === 'Live' || r === '24h') handleTimeframeChange('day');
                else if (r === '7d') handleTimeframeChange('week');
                else if (r === '30d') handleTimeframeChange('month');
              }}
            />

            <LiveChart
              title="Upstream Latency & Error Rate Performance"
              series={healthChartSeries}
              data={systemHealthChartData}
              height={220}
              showNowMarker={true}
            />
          </div>

          {/* SaaS Trend Charts (Area Graph, Top Geographies, Platform Breakdown, Status Codes) */}
          <SaaSTrendCharts 
            activityData={activeTimelineData || []}
            timeframe={activityTimeframe}
            browserBreakdown={analytics?.browserBreakdown || []}
            osBreakdown={analytics?.osBreakdown || []}
            deviceBreakdown={analytics?.deviceBreakdown || []}
            devicesList={devicesList}
            trafficLogs={trafficLogs}
          />
        </div>
      )}

      {/* ========================================================================= */}
      {/* TAB: VISITED DEVICES & INTELLIGENCE */}
      {/* ========================================================================= */}
      {activeTab === 'devices' && (
        <VisitedDevicesTab
          devicesList={devicesList}
          totalDevicesCount={totalDevicesCount}
          totalEmbedCallsCount={totalEmbedCallsCount}
          topEmbedReferrers={topEmbedReferrers}
          searchQuery={deviceSearchQuery}
          onSearchChange={setDeviceSearchQuery}
          sortBy={deviceSortBy}
          onSortChange={setDeviceSortBy}
          filter={deviceFilter}
          onFilterChange={setDeviceFilter}
          onInspectDevice={handleInspectDevice}
          onFilterDeviceTraffic={handleFilterByDevice}
          onBlockIp={handleBlockIp}
          onRefresh={() => fetchData(true)}
          refreshing={refreshing}
          copiedId={copiedId}
          onCopy={handleCopy}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: 3RD PARTY EXTERNAL APIS & SCRAPERS */}
      {/* ========================================================================= */}
      {activeTab === 'thirdparty' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '1.5rem' }}>

          {/* Header Card */}
          <div className="va-panel" style={{padding: '1.25rem 1.5rem', display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '12px'}}>
            <div>
              <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                <Zap size={20} color="#ec4899" />
                <h3 style={{ margin: 0, fontSize: '1.1rem', fontWeight: 600 }}>Third-Party APIs & Scrapers</h3>
                <span style={{
                  padding: '2px 8px',
                  borderRadius: '10px',
                  backgroundColor: 'rgba(236, 72, 153, 0.15)',
                  border: '1px solid rgba(236, 72, 153, 0.3)',
                  color: '#ec4899',
                  fontSize: '0.72rem',
                  fontWeight: 700
                }}>
                  Upstream Telemetry
                </span>
              </div>
              <p style={{ margin: '4px 0 0', color: 'var(--text-muted)', fontSize: '0.76rem' }}>
                Performance tracking, latency metrics, and health tests for external services: VLR.gg (Esports Scraper), Trakt.tv, TheMovieDB, and OpenSubtitles.
              </p>
            </div>

            <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
              <button
                onClick={handlePingThirdParty}
                disabled={thirdPartyPingLoading}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: '6px',
                  padding: '7px 14px',
                  borderRadius: '6px',
                  backgroundColor: 'rgba(236, 72, 153, 0.15)',
                  border: '1px solid rgba(236, 72, 153, 0.4)',
                  color: '#ec4899',
                  fontSize: '0.78rem',
                  fontWeight: 600,
                  cursor: thirdPartyPingLoading ? 'not-allowed' : 'pointer',
                  opacity: thirdPartyPingLoading ? 0.7 : 1,
                  transition: 'background-color var(--speed)'
                }}
                title="Test live connectivity and response times of upstream providers"
              >
                <RefreshCw size={13} className={thirdPartyPingLoading ? 'animate-spin' : ''} />
                <span>{thirdPartyPingLoading ? 'Pinging Providers...' : 'Ping Providers Now'}</span>
              </button>

              <button data-variant="outline"
                onClick={() => {
                  setSelectedCategories(['3rdparty']);
                  setSelectedProvider('all');
                  setActiveTab('traffic');
                }}
                className="va-btn"
              >
                <Radio size={13} color="var(--accent)" />
                <span>View in Traffic Feed</span>
              </button>
            </div>
          </div>

          {/* Top KPI Ribbon */}
          <div style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 200px), 1fr))',
            gap: '1rem'
          }}>
            <div className="va-panel" style={{padding: '1rem 1.15rem'}}>
              <div style={{ fontSize: '0.7rem', color: 'var(--text-muted)', textTransform: 'uppercase', fontWeight: 600 }}>Total 3rd Party Calls</div>
              <div style={{ fontSize: '1.4rem', fontWeight: 700, color: '#ec4899', marginTop: '4px' }}>
                {analytics?.thirdPartyStats?.totalRequests?.toLocaleString() ?? 0}
              </div>
              <div style={{ fontSize: '0.72rem', color: 'var(--text-muted)', marginTop: '2px' }}>
                {analytics?.timeframeSummary?.thirdPartyRatio || '0%'} of all requests
              </div>
            </div>

            <div className="va-panel" style={{padding: '1rem 1.15rem'}}>
              <div style={{ fontSize: '0.7rem', color: 'var(--text-muted)', textTransform: 'uppercase', fontWeight: 600 }}>Data Transferred</div>
              <div style={{ fontSize: '1.4rem', fontWeight: 700, color: 'var(--accent)', marginTop: '4px' }}>
                {formatBytes(analytics?.thirdPartyStats?.totalBytes ?? 0)}
              </div>
              <div style={{ fontSize: '0.72rem', color: 'var(--text-muted)', marginTop: '2px' }}>
                Upstream payload volume
              </div>
            </div>

            <div className="va-panel" style={{padding: '1rem 1.15rem'}}>
              <div style={{ fontSize: '0.7rem', color: 'var(--text-muted)', textTransform: 'uppercase', fontWeight: 600 }}>Average Latency</div>
              <div style={{ fontSize: '1.4rem', fontWeight: 700, color: 'var(--warning)', marginTop: '4px' }}>
                {analytics?.thirdPartyStats?.avgLatencyMs ?? 0} <span style={{ fontSize: '0.9rem', fontWeight: 500 }}>ms</span>
              </div>
              <div style={{ fontSize: '0.72rem', color: 'var(--text-muted)', marginTop: '2px' }}>
                Scraping & proxy round-trip
              </div>
            </div>

            <div className="va-panel" style={{padding: '1rem 1.15rem'}}>
              <div style={{ fontSize: '0.7rem', color: 'var(--text-muted)', textTransform: 'uppercase', fontWeight: 600 }}>Active Endpoints</div>
              <div style={{ fontSize: '1.4rem', fontWeight: 700, color: 'var(--accent)', marginTop: '4px' }}>
                {analytics?.thirdPartyStats?.endpoints?.length ?? 0}
              </div>
              <div style={{ fontSize: '0.72rem', color: 'var(--text-muted)', marginTop: '2px' }}>
                Unique proxied paths
              </div>
            </div>
          </div>

          {/* Upstream Providers Grid */}
          <div style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 280px), 1fr))',
            gap: '1.25rem'
          }}>
            {[
              {
                id: 'vlr',
                name: 'VLR.gg',
                tag: 'Esports Scraper',
                desc: 'Scrapes live match scores, tournament brackets, and team telemetry from vlr.gg',
                color: '#ec4899',
                pingName: 'VLR.gg (Esports Scraper)'
              },
              {
                id: 'trakt',
                name: 'Trakt.tv',
                tag: 'Cloud Sync & Scrobble',
                desc: 'Synchronizes watch history, ratings, and playback scrobbling with Trakt cloud',
                color: 'var(--danger)',
                pingName: 'Trakt.tv (Scrobbler & Sync)'
              },
              {
                id: 'tmdb',
                name: 'TheMovieDB',
                tag: 'Metadata & Posters',
                desc: 'Fetches high-resolution poster art, episode titles, cast bios, and metadata',
                color: 'var(--accent)',
                pingName: 'TheMovieDB (Metadata & Posters)'
              },
              {
                id: 'opensubtitles',
                name: 'OpenSubtitles',
                tag: 'Subtitle Downloader',
                desc: 'Multi-language subtitle search, synchronizations, and VTT / SRT downloads',
                color: 'var(--success)',
                pingName: 'OpenSubtitles'
              }
            ].map((provider) => {
              const svcStats = analytics?.thirdPartyStats?.services?.find(
                s => (s.name || s.service || '').toLowerCase().includes(provider.id)
              );
              const pingResult = thirdPartyPingResults?.find(
                p => p.name.toLowerCase().includes(provider.id)
              );

              return (
                <div key={provider.id} className="va-panel" style={{display: 'flex', flexDirection: 'column', gap: '12px'}}>
                  {/* Provider Header */}
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start' }}>
                    <div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                        <span style={{ fontSize: '1rem', fontWeight: 700, color: 'var(--text-primary)' }}>{provider.name}</span>
                        <span style={{
                          fontSize: '0.66rem',
                          fontWeight: 700,
                          padding: '2px 6px',
                          borderRadius: '4px',
                          backgroundColor: `${provider.color}18`,
                          border: `1px solid ${provider.color}40`,
                          color: provider.color
                        }}>
                          {provider.tag}
                        </span>
                      </div>
                      <p style={{ margin: '4px 0 0', fontSize: '0.72rem', color: 'var(--text-muted)', lineHeight: '1.3' }}>
                        {provider.desc}
                      </p>
                    </div>

                    {/* Ping Badge if available */}
                    {pingResult && (
                      <span style={{
                        display: 'inline-flex',
                        alignItems: 'center',
                        gap: '4px',
                        padding: '2px 7px',
                        borderRadius: '10px',
                        fontSize: '0.68rem',
                        fontWeight: 600,
                        backgroundColor: pingResult.status === 'online' ? 'rgba(34, 197, 94, 0.15)' : 'rgba(239, 68, 68, 0.15)',
                        color: pingResult.status === 'online' ? 'var(--success)' : 'var(--danger)',
                        border: `1px solid ${pingResult.status === 'online' ? 'rgba(34, 197, 94, 0.3)' : 'rgba(239, 68, 68, 0.3)'}`
                      }}>
                        <span style={{ width: '5px', height: '5px', borderRadius: '50%', backgroundColor: pingResult.status === 'online' ? 'var(--success)' : 'var(--danger)' }} />
                        {pingResult.status === 'online' ? `${pingResult.latencyMs}ms` : 'Error'}
                      </span>
                    )}
                  </div>

                  {/* Provider Metrics Strip */}
                  <div style={{
                    display: 'grid',
                    gridTemplateColumns: 'repeat(3, 1fr)',
                    gap: '8px',
                    padding: '8px',
                    backgroundColor: 'var(--surface-2)',
                    borderRadius: '8px',
                    textAlign: 'center'
                  }}>
                    <div>
                      <div style={{ fontSize: '0.64rem', color: 'var(--text-muted)', textTransform: 'uppercase' }}>Requests</div>
                      <div style={{ fontSize: '0.95rem', fontWeight: 700, color: 'var(--text-primary)', marginTop: '2px' }}>
                        {svcStats?.requests?.toLocaleString() ?? 0}
                      </div>
                    </div>
                    <div>
                      <div style={{ fontSize: '0.64rem', color: 'var(--text-muted)', textTransform: 'uppercase' }}>Bandwidth</div>
                      <div style={{ fontSize: '0.95rem', fontWeight: 700, color: 'var(--accent)', marginTop: '2px' }}>
                        {formatBytes(svcStats?.bytes ?? 0)}
                      </div>
                    </div>
                    <div>
                      <div style={{ fontSize: '0.64rem', color: 'var(--text-muted)', textTransform: 'uppercase' }}>Avg Latency</div>
                      <div style={{ fontSize: '0.95rem', fontWeight: 700, color: 'var(--warning)', marginTop: '2px' }}>
                        {svcStats?.avgLatencyMs ? `${svcStats.avgLatencyMs}ms` : '—'}
                      </div>
                    </div>
                  </div>

                  {/* Action Link */}
                  <button
                    onClick={() => {
                      setSelectedProvider(provider.id);
                      setSelectedCategories(['3rdparty']);
                      setActiveTab('traffic');
                    }}
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      gap: '5px',
                      padding: '6px 12px',
                      borderRadius: '6px',
                      backgroundColor: `${provider.color}12`,
                      border: `1px solid ${provider.color}35`,
                      color: provider.color,
                      fontSize: '0.74rem',
                      fontWeight: 600,
                      cursor: 'pointer',
                      transition: 'background-color var(--speed)'
                    }}
                  >
                    <span>Filter {provider.name} in Traffic Feed</span>
                    <ChevronRight size={12} />
                  </button>
                </div>
              );
            })}
          </div>

          {/* Endpoints Detailed Table */}
          <div className="va-panel va-flush" style={{overflow: 'hidden'}}>
            <div style={{
              padding: '1.15rem 1.5rem',
              borderBottom: '1px solid var(--border-color)',
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center'
            }}>
              <div>
                <h3 style={{ margin: 0, fontSize: '0.98rem', fontWeight: 600 }}>External Endpoint Invocations</h3>
                <p style={{ margin: '2px 0 0', color: 'var(--text-muted)', fontSize: '0.74rem' }}>
                  Granular performance per 3rd-party proxied route
                </p>
              </div>
              <span style={{ fontSize: '0.72rem', color: 'var(--text-muted)' }}>
                {analytics?.thirdPartyStats?.endpoints?.length ?? 0} endpoints tracked
              </span>
            </div>

            <div style={{ overflowX: 'auto' }}>
              <table style={{ width: '100%', borderCollapse: 'collapse', textAlign: 'left', fontSize: '0.8rem' }}>
                <thead>
                  <tr style={{
                    backgroundColor: 'var(--surface-2)',
                    color: 'var(--text-muted)',
                    borderBottom: '1px solid var(--border-color)',
                    fontSize: '0.7rem',
                    textTransform: 'uppercase',
                    letterSpacing: '0.04em'
                  }}>
                    <th style={{ padding: '9px 14px' }}>Service</th>
                    <th style={{ padding: '9px 14px' }}>Proxied Endpoint</th>
                    <th style={{ padding: '9px 14px' }}>Requests</th>
                    <th style={{ padding: '9px 14px' }}>Data Volume</th>
                    <th style={{ padding: '9px 14px' }}>Avg Latency</th>
                    <th style={{ padding: '9px 14px' }}>Errors</th>
                    <th style={{ padding: '9px 14px' }}>Last Invoked</th>
                    <th style={{ padding: '9px 14px', textAlign: 'right' }}>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {analytics?.thirdPartyStats?.endpoints && analytics.thirdPartyStats.endpoints.length > 0 ? (
                    analytics.thirdPartyStats.endpoints.map((ep) => {
                      const isVlr = ep.service.toLowerCase().includes('vlr');
                      const serviceColor = isVlr ? '#ec4899' : ep.service.toLowerCase().includes('trakt') ? 'var(--danger)' : 'var(--accent)';
                      const isHighLatency = (ep.avgLatencyMs || 0) > 1000;

                      return (
                        <tr key={ep.path} style={{
                          borderBottom: '1px solid var(--border-color)',
                          transition: 'background-color 0.15s ease'
                        }}>
                          <td style={{ padding: '9px 14px' }}>
                            <span style={{
                              padding: '2px 6px',
                              borderRadius: '4px',
                              backgroundColor: `${serviceColor}18`,
                              border: `1px solid ${serviceColor}35`,
                              color: serviceColor,
                              fontSize: '0.7rem',
                              fontWeight: 700
                            }}>
                              {ep.service}
                            </span>
                          </td>
                          <td style={{ padding: '9px 14px', fontFamily: 'monospace' }}>
                            <span style={{ color: 'var(--text-primary)', fontWeight: 600 }}>{ep.path}</span>
                          </td>
                          <td style={{ padding: '9px 14px', fontWeight: 600 }}>
                            {ep.requests.toLocaleString()}
                          </td>
                          <td style={{ padding: '9px 14px', color: 'var(--accent)' }}>
                            {formatBytes(ep.bytes)}
                          </td>
                          <td style={{ padding: '9px 14px' }}>
                            <span style={{
                              color: isHighLatency ? 'var(--danger)' : (ep.avgLatencyMs > 300 ? 'var(--warning)' : 'var(--success)'),
                              fontWeight: 600
                            }}>
                              {ep.avgLatencyMs} ms
                            </span>
                          </td>
                          <td style={{ padding: '9px 14px' }}>
                            {ep.errorCount > 0 ? (
                              <span style={{ color: 'var(--danger)', fontWeight: 600 }}>{ep.errorCount}</span>
                            ) : (
                              <span style={{ color: 'var(--text-muted)' }}>0</span>
                            )}
                          </td>
                          <td style={{ padding: '9px 14px', color: 'var(--text-muted)', fontSize: '0.74rem' }}>
                            {ep.lastCalled ? String(ep.lastCalled).slice(0, 19).replace('T', ' ') : '—'}
                          </td>
                          <td style={{ padding: '9px 14px', textAlign: 'right' }}>
                            <button
                              onClick={() => {
                                setTrafficSearchQuery(ep.path);
                                setSelectedCategories(['3rdparty']);
                                setActiveTab('traffic');
                              }}
                              style={{
                                padding: '3px 8px',
                                borderRadius: '4px',
                                backgroundColor: 'rgba(56, 189, 248, 0.1)',
                                border: '1px solid rgba(56, 189, 248, 0.25)',
                                color: 'var(--accent-color)',
                                fontSize: '0.7rem',
                                fontWeight: 600,
                                cursor: 'pointer'
                              }}
                              title="Filter Traffic feed to this endpoint"
                            >
                              Inspect Traffic
                            </button>
                          </td>
                        </tr>
                      );
                    })
                  ) : (
                    <tr>
                      <td colSpan={8} style={{ padding: '2rem 1rem', textAlign: 'center', color: 'var(--text-muted)' }}>
                        No third-party endpoint invocations captured for the current timeframe.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {/* ========================================================================= */}
      {/* TAB: OPEN SESSIONS & LIVE VISITORS */}
      {/* ========================================================================= */}
      {activeTab === 'sessions' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '20px' }}>
          <SessionList
            token={adminToken!} sessions={viewers}
            onSendMessage={handleSendSessionMessage}
            onTerminateSession={handleTerminatePlaybackSession}
          />
          <OpenSessionsTab
            sessions={overview?.activeUsers || []}
            onTerminateSession={handleTerminateSession}
            onFilterSessionLogs={handleFilterSessionLogs}
            onFilterDeviceTraffic={handleFilterByDevice}
            onBlockIp={handleBlockIp}
            onRefresh={() => fetchData(true)}
            refreshing={refreshing}
            copiedId={copiedId}
            onCopy={handleCopy}
          />
        </div>
      )}

      {/* ========================================================================= */}
      {/* TAB: LIVE TRAFFIC FEED & REAL-TIME INSPECTOR */}
      {/* ========================================================================= */}
      {activeTab === 'traffic' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '16px' }}>
          {(selectedDeviceIdFilter || selectedCategories.length < ALL_CATEGORIES.length || errorsOnly || selectedProvider !== 'all' || embedOnlyFilter || trafficSearchQuery) &&
            <button className="va-filter-reset" onClick={handleResetFilters}>Clear applied filters ×</button>}
          <TrafficTools
            token={adminToken!} logs={normalizedTrafficRows}
            isPaused={isStreamPaused}
            bufferedCount={bufferedTraffic.length}
            onTogglePause={() => { if (isStreamPaused) flushBufferedEvents(); setIsStreamPaused(p => !p); }}
            onApplyBuffer={flushBufferedEvents}
            onCopy={handleCopy}
          />
        </div>
      )}

      {/* ========================================================================= */}
      {/* TAB 4: REGISTERED ACCOUNTS (FOCUSED, NO CLUTTER) */}
      {/* ========================================================================= */}
      {activeTab === 'users' && (
        <div className="va-panel va-flush" style={{overflow: 'hidden'}}>
          <div style={{
            padding: '1.15rem 1.5rem',
            borderBottom: '1px solid var(--border-color)',
            display: 'flex',
            justifyContent: 'space-between',
            alignItems: 'center'
          }}>
            <div>
              <h3 style={{ margin: 0, fontSize: '1rem', fontWeight: 600 }}>User Accounts</h3>
              <p style={{ margin: '2px 0 0', color: 'var(--text-muted)', fontSize: '0.75rem' }}>
                Registered profiles and storage architectures
              </p>
            </div>
            <span style={{ fontSize: '0.78rem', color: 'var(--text-muted)' }}>
              {usersList.length} Total Registered
            </span>
          </div>

          <div style={{ overflowX: 'auto' }}>
            <table style={{ width: '100%', borderCollapse: 'collapse', textAlign: 'left', fontSize: '0.82rem' }}>
              <thead>
                <tr style={{
                  backgroundColor: 'var(--surface-2)',
                  color: 'var(--text-muted)',
                  borderBottom: '1px solid var(--border-color)',
                  fontSize: '0.72rem',
                  textTransform: 'uppercase',
                  letterSpacing: '0.04em'
                }}>
                  <th style={{ padding: '10px 14px' }}>User ID</th>
                  <th style={{ padding: '10px 14px' }}>Name / Username</th>
                  <th style={{ padding: '10px 14px' }}>Storage Architecture</th>
                  <th style={{ padding: '10px 14px' }}>Created Date</th>
                  <th style={{ padding: '10px 14px' }}>History</th>
                  <th style={{ padding: '10px 14px' }}>Bookmarks</th>
                </tr>
              </thead>
              <tbody>
                {usersList.length > 0 ? (
                  usersList.map((account) => {
                    const isCloud = account.storageMode.includes('PostgreSQL');
                    return (
                      <tr key={account.userId} style={{
                        borderBottom: '1px solid var(--border-color)'
                      }}>
                        <td style={{ padding: '10px 14px', fontFamily: 'monospace', color: 'var(--text-muted)' }}>
                          {account.userId}
                        </td>
                        <td style={{ padding: '10px 14px' }}>
                          <div style={{ fontWeight: 600 }}>{account.name}</div>
                          {account.username && (
                            <div style={{ fontSize: '0.72rem', color: 'var(--accent-color)' }}>@{account.username}</div>
                          )}
                        </td>
                        <td style={{ padding: '10px 14px' }}>
                          <span style={{
                            display: 'inline-flex',
                            alignItems: 'center',
                            gap: '5px',
                            padding: '2px 8px',
                            borderRadius: '10px',
                            fontSize: '0.72rem',
                            fontWeight: 600,
                            backgroundColor: isCloud ? 'rgba(56, 189, 248, 0.12)' : 'rgba(148, 163, 184, 0.12)',
                            color: isCloud ? 'var(--accent)' : 'var(--text-2)'
                          }}>
                            {isCloud ? <Database size={11} /> : <HardDrive size={11} />}
                            {account.storageMode}
                          </span>
                        </td>
                        <td style={{ padding: '10px 14px', color: 'var(--text-muted)', fontSize: '0.78rem' }}>
                          {account.createdAt ? new Date(account.createdAt).toLocaleDateString() : 'N/A'}
                        </td>
                        <td style={{ padding: '10px 14px', fontWeight: 600 }}>
                          {account.historyCount || 0}
                        </td>
                        <td style={{ padding: '10px 14px', fontWeight: 600 }}>
                          {account.bookmarksCount || 0}
                        </td>
                      </tr>
                    );
                  })
                ) : (
                  <tr>
                    <td colSpan={6} style={{ padding: '2.5rem', textAlign: 'center', color: 'var(--text-muted)' }}>
                      No registered user profiles found.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* ========================================================================= */}
      {/* TAB: WEBHOOKS CONSOLE & DISPATCH AUDIT */}
      {/* ========================================================================= */}
      {activeTab === 'webhooks' && (
        <WebhooksTab
          webhooks={webhooksList}
          deliveries={webhookDeliveries}
          onCreateWebhook={handleCreateWebhook}
          onUpdateWebhook={handleUpdateWebhook}
          onDeleteWebhook={handleDeleteWebhook}
          onTestWebhook={handleTestWebhook}
          onRefresh={() => fetchData(true)}
          refreshing={refreshing}
          copiedId={copiedId}
          onCopy={handleCopy}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: ALERT RULES & NOTIFICATION CENTER */}
      {/* ========================================================================= */}
      {activeTab === 'alerts' && (
        <AlertRuleEditor
          rules={alertRules}
          onSaveRule={handleSaveAlertRule}
          onDeleteRule={handleDeleteAlertRule}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: SECURITY & ACCESS CONTROL */}
      {/* ========================================================================= */}
      {activeTab === 'security' && (
        <BlockListManager
          blockList={blockList}
          suggestions={autoBlockSuggestions}
          adminSessions={adminSessions}
          onBlock={handleBlockTarget}
          onUnblock={handleUnblockTarget}
          onDismissSuggestion={handleDismissAutoBlock}
          onSignOutEverywhere={handleSignOutEverywhere}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: PLAYBACK QUALITY & STREAMING METRICS */}
      {/* ========================================================================= */}
      {activeTab === 'playback' && (
        <PlaybackQuality
          metrics={playbackQualityMetrics}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: CONTENT INSIGHTS & RETENTION COHORTS */}
      {/* ========================================================================= */}
      {activeTab === 'content' && (
        <ContentInsights
          insights={contentInsights}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: GEOGRAPHY & TRAFFIC MAP */}
      {/* ========================================================================= */}
      {activeTab === 'geo' && (
        <GeoAnalytics
          geoStats={geoStats}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: ERROR TRACKING & FINGERPRINTS */}
      {/* ========================================================================= */}
      {activeTab === 'errors' && (
        <ErrorGroups
          errorGroups={errorGroups}
          onResolveError={handleResolveError}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: INFRASTRUCTURE HEALTH & INCIDENTS */}
      {/* ========================================================================= */}
      {activeTab === 'infra' && (
        <InfraHealth
          infra={infraStatus}
          incidentTimeline={incidentTimeline}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: AUDIT LOG TRAIL */}
      {/* ========================================================================= */}
      {activeTab === 'audit' && (
        <AuditLogViewer
          logs={auditLogs}
        />
      )}

      {/* ========================================================================= */}
      {/* TAB: MAINTENANCE & POLICY */}
      {/* ========================================================================= */}
            {/* TAB: ONLINE STREAMS & EMBEDS */}
      {activeTab === 'embeds' && (
        <EmbedProvidersTab
          onNotify={(msg) => showToast(msg)}
          token={adminToken || undefined}
        />
      )}

      {activeTab === 'system' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '24px' }}>
          <MaintenanceBroadcast key={maintenanceConfig.updatedAt || "initial"}
            maintenance={maintenanceConfig}
            announcements={announcements}
            onUpdateMaintenance={handleUpdateMaintenance}
            onSaveAnnouncement={handleSaveAnnouncement}
            onDeleteAnnouncement={handleDeleteAnnouncement}
          />
          <DataRetention
            config={dataRetentionConfig}
            onUpdateConfig={handleUpdateDataRetention}
          />
        </div>
      )}

            </>
          )}
        </main>
      </div>

      {/* ========================================================================= */}
      {/* MODAL: VISITOR DEVICE DOSSIER & INTELLIGENCE INSPECTION */}
      {/* ========================================================================= */}
      {selectedDeviceDetail && (
        <DeviceDetailModal
          device={selectedDeviceDetail}
          logs={selectedDeviceLogs}
          loading={deviceDetailLoading}
          onClose={() => setSelectedDeviceDetail(null)}
          onFilterDeviceLogs={handleFilterByDevice}
          onBlockIp={handleBlockIp}
          onCopy={handleCopy}
          copiedId={copiedId}
        />
      )}
    </div>
  );
};
