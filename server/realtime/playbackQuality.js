import { defaults } from './audience.js';
import crypto from 'crypto';

import fs from 'fs';
import path from 'path';
import { globalEventBus } from './eventBus.js';

/**
 * Enterprise Playback Quality, Content Insights, Geo & Infra Analytics Manager
 * Tracks actual live streaming sessions, real database insights, and real host infrastructure metrics.
 */
export class AnalyticsAndAdminManager {
  constructor(options = {}) {
    this.viewerActions = new Map();
    this.streamLimit = 999;
    this.playbackSessions = new Map(); // sessionId -> active stream info
    this.errorGroups = new Map(); // fingerprint -> error group
    this.maintenanceConfig = {
      enabled: false,
      message: 'Valor is currently undergoing scheduled platform maintenance. We will be back online shortly.',
      estimatedEndTime: null,
      updatedAt: new Date().toISOString(),
      updatedBy: 'system'
    };
    this.announcements = [];
    this.proxyConfig = { ...defaults };
    this.dataRetentionConfig = {
      rawLogsRetentionDays: 30,
      aggregatesRetentionDays: 365,
      autoPruneEnabled: false,
      estimatedStorageMb: 0
    };
    this.dataStore = null;
    this.embedProviders = null;
    this.settingsPath = path.join(process.cwd(), '.valor_data', 'admin-settings.json');
    if (fs.existsSync(this.settingsPath)) {
      const saved = JSON.parse(fs.readFileSync(this.settingsPath, 'utf8'));
      this.streamLimit = saved.streamLimit ?? 999;
      this.proxyConfig = saved.proxyConfig ?? this.proxyConfig;
      this.maintenanceConfig = saved.maintenanceConfig ?? this.maintenanceConfig;
      this.embedProviders = saved.embedProviders ?? null;
      this.announcements = saved.announcements ?? [];
      this.dataRetentionConfig = saved.dataRetentionConfig ?? this.dataRetentionConfig;
    }
  }

  saveSettings() {
    const { maintenanceConfig, announcements, dataRetentionConfig } = this;
    fs.mkdirSync(path.dirname(this.settingsPath), { recursive: true });
    const tmp = this.settingsPath + '.' + process.pid;
    fs.writeFileSync(tmp, JSON.stringify({ streamLimit: this.streamLimit, proxyConfig: this.proxyConfig, maintenanceConfig, announcements, dataRetentionConfig, embedProviders: this.embedProviders }), { mode: 0o600 });
    fs.renameSync(tmp, this.settingsPath);
  }

  setDataStore(ds) {
    this.dataStore = ds;
  }

  /**
   * Log an error and group by fingerprint
   */
  recordError({ errorName, message, stack, request = null, clientIp = '127.0.0.1', userId = null }) {
    const fingerprint = `${errorName || 'Error'}_${(message || '').slice(0, 40).replace(/[^a-zA-Z0-9]/g, '_')}`;
    let group = this.errorGroups.get(fingerprint);

    if (group) {
      group.count++;
      group.lastSeen = new Date().toISOString();
      if (group.status === 'resolved') group.status = 'active'; // Reopen
      if (userId && !group.affectedUserIds?.includes(userId)) {
        if (!group.affectedUserIds) group.affectedUserIds = [];
        group.affectedUserIds.push(userId);
        group.affectedUsers = group.affectedUserIds.length;
      }
    } else {
      group = {
        fingerprint,
        errorName: errorName || 'GeneralError',
        message: message || 'Unknown error occurred',
        count: 1,
        firstSeen: new Date().toISOString(),
        lastSeen: new Date().toISOString(),
        affectedUsers: 1,
        affectedUserIds: userId ? [userId] : [],
        status: 'active',
        sampleRequest: request || {
          method: 'UNKNOWN',
          url: '/unknown',
          clientIp,
          userAgent: ''
        }
      };
      this.errorGroups.set(fingerprint, group);
    }

    // Publish to event bus
    globalEventBus.publish({
      type: 'error.logged',
      actor: `client:${clientIp}`,
      subject: `error:${fingerprint}`,
      data: group
    });

    return group;
  }

  resolveError(fingerprint) {
    const group = this.errorGroups.get(fingerprint);
    if (!group) return null;
    group.status = 'resolved';
    return group;
  }

  getErrorGroups() {
    return Array.from(this.errorGroups.values()).sort((a, b) => new Date(b.lastSeen) - new Date(a.lastSeen));
  }

  /**
   * Playback Quality breakdown statistics calculated from active sessions
   */
  getPlaybackQualityMetrics() {
    const sessions = Array.from(this.playbackSessions.values());
    const totalSessions = sessions.length;

    let avgStartup = 0;
    let avgBuffering = 0;
    let avgBitrate = 0;
    let errorCount = 0;

    if (totalSessions > 0) {
      avgStartup = Math.round(sessions.reduce((acc, s) => acc + (s.startupTimeMs || 0), 0) / totalSessions);
      avgBuffering = Number((sessions.reduce((acc, s) => acc + (s.bufferingRatioPct || 0), 0) / totalSessions).toFixed(2));
      avgBitrate = Math.round(sessions.reduce((acc, s) => acc + (s.bitrateKbps || 0), 0) / totalSessions);
      errorCount = sessions.filter(s => s.hasError || s.status === 'error').length;
    }

    const byTitleMap = new Map();
    const byDeviceMap = new Map();
    const byRegionMap = new Map();

    for (const s of sessions) {
      if (s.title) {
        const t = byTitleMap.get(s.title) || { title: s.title, startupMs: 0, bufferingPct: 0, bitrateKbps: 0, errorRate: 0, views: 0 };
        t.views++;
        t.startupMs = Math.round((t.startupMs + (s.startupTimeMs || 0)) / 2);
        t.bufferingPct = Number(((t.bufferingPct + (s.bufferingRatioPct || 0)) / 2).toFixed(2));
        t.bitrateKbps = Math.round((t.bitrateKbps + (s.bitrateKbps || 0)) / 2);
        byTitleMap.set(s.title, t);
      }
      if (s.device) {
        const d = byDeviceMap.get(s.device) || { device: s.device, startupMs: 0, bufferingPct: 0, errorRate: 0, count: 0 };
        d.count++;
        d.startupMs = Math.round((d.startupMs + (s.startupTimeMs || 0)) / 2);
        d.bufferingPct = Number(((d.bufferingPct + (s.bufferingRatioPct || 0)) / 2).toFixed(2));
        byDeviceMap.set(s.device, d);
      }
      if (s.country || s.countryCode) {
        const reg = s.country || s.countryCode;
        const r = byRegionMap.get(reg) || { region: reg, startupMs: 0, bufferingPct: 0, bitrateKbps: 0, errorRate: 0, count: 0 };
        r.count++;
        r.startupMs = Math.round((r.startupMs + (s.startupTimeMs || 0)) / 2);
        r.bufferingPct = Number(((r.bufferingPct + (s.bufferingRatioPct || 0)) / 2).toFixed(2));
        r.bitrateKbps = Math.round((r.bitrateKbps + (s.bitrateKbps || 0)) / 2);
        byRegionMap.set(reg, r);
      }
    }

    const byDevice = Array.from(byDeviceMap.values()).map(d => ({
      ...d,
      share: totalSessions > 0 ? Math.round((d.count / totalSessions) * 100) : 0
    }));

    return {
      summary: {
        avgStartupTimeMs: avgStartup,
        avgBufferingRatioPct: avgBuffering,
        avgBitrateKbps: avgBitrate,
        playbackErrorRatePct: totalSessions > 0 ? Number(((errorCount / totalSessions) * 100).toFixed(2)) : 0,
        totalSessionsTracked: totalSessions
      },
      byTitle: Array.from(byTitleMap.values()),
      byDevice,
      byRegion: Array.from(byRegionMap.values())
    };
  }

  /**
   * Content Insights dynamically aggregated from real SQLite/PG playback history
   */
  getContentInsights() {
    let topTitles = [];
    let topEpisodes = [];
    let audienceBreakdown = {
      newVisitorsPct: 100,
      returningVisitorsPct: 0,
      avgDailyWatchTimeMinutes: 0
    };

    if (this.dataStore && this.dataStore.sqliteDb) {
      try {
        const rows = this.dataStore.sqliteDb.prepare(`
          SELECT title as name, COUNT(DISTINCT userId) as playCount, AVG(CASE WHEN duration > 0 THEN currentTime / duration END) as completion, SUM(totalTimeWatched) as totalTime
          FROM history
          WHERE title IS NOT NULL AND title != ''
          GROUP BY title
          ORDER BY playCount DESC
          LIMIT 10
        `).all();

        if (rows && rows.length > 0) {
          topTitles = rows.map(r => ({
            title: r.name,
            watchTimeHours: Number(((r.totalTime || 0) / 3600).toFixed(1)),
            completionRatePct: Math.min(100, Math.round((r.completion || 0) * 100)),
            uniqueViewers: r.playCount
          }));
        }

        const devRows = this.dataStore.sqliteDb.prepare(`
          SELECT COUNT(*) as total,
                 SUM(CASE WHEN visit_count > 1 THEN 1 ELSE 0 END) as repeatCount
          FROM analytics_devices
        `).get();

        if (devRows && devRows.total > 0) {
          const retPct = Math.round(((devRows.repeatCount || 0) / devRows.total) * 100);
          audienceBreakdown.returningVisitorsPct = retPct;
          audienceBreakdown.newVisitorsPct = Math.max(0, 100 - retPct);
        }
      } catch {}
    }

    return {
      topTitles,
      topEpisodes,
      audienceBreakdown,
      retentionCohorts: []
    };
  }

  /**
   * Geographic insights computed from real recorded devices & telemetry logs
   */
  async getGeoStats() {
    const countriesMap = new Map();
    const citiesMap = new Map();
    let totalVisitors = 0;

    if (this.dataStore) {
      try {
        const query = `SELECT country, country_code AS "countryCode", city, COUNT(*) AS visitors,
          SUM(bytes_transferred) AS "totalBytes" FROM analytics_devices
          WHERE country IS NOT NULL AND country NOT IN ('', 'Unknown','Disabled')
          GROUP BY country, country_code, city ORDER BY visitors DESC`;
        const rows = this.dataStore.isPgConnected
          ? (await this.dataStore.pgPool.query(query)).rows : this.dataStore.sqliteDb.prepare(query).all();
        for (const r of rows) {
          r.visitors = Number(r.visitors);
          totalVisitors += r.visitors;
          const cCode = r.countryCode || 'UN';
          const cName = r.country || 'Unknown';
          const prevC = countriesMap.get(cName) || { country: cName, code: cCode, visitors: 0, bandwidthGb: 0 };
          prevC.visitors += r.visitors;
          prevC.bandwidthGb += Number(((r.totalBytes || 0) / (1024 * 1024 * 1024)).toFixed(2));
          countriesMap.set(cName, prevC);

          if (r.city && r.city !== 'Unknown') {
            const prevCity = citiesMap.get(r.city) || { city: r.city, country: cName, visitors: 0, bandwidthGb: 0 };
            prevCity.visitors += r.visitors;
            prevCity.bandwidthGb += Number(((r.totalBytes || 0) / (1024 * 1024 * 1024)).toFixed(2));
            citiesMap.set(r.city, prevCity);
          }
        }
      } catch {}
    }

    const countries = Array.from(countriesMap.values()).map(c => ({
      ...c,
      bandwidthGb: Number(c.bandwidthGb.toFixed(2)),
      sharePct: totalVisitors > 0 ? Number(((c.visitors / totalVisitors) * 100).toFixed(1)) : 0
    })).sort((a, b) => b.visitors - a.visitors);

    const cities = Array.from(citiesMap.values()).map(c => ({
      ...c,
      bandwidthGb: Number(c.bandwidthGb.toFixed(2))
    })).sort((a, b) => b.visitors - a.visitors);

    return { countries, cities };
  }

  /**
   * Real infrastructure status and 24h history
   */
  /**
   * Session control: Send in-stream message to viewer
   */
  updateViewer(sessionId, account, player, info) {
    const now = Date.now();
    this.expireViewers(now);
    const action = this.viewerActions.get(sessionId);
    if (action?.ended) return action;
    if (action) this.viewerActions.delete(sessionId);
    if (!player?.active) {
      this.playbackSessions.delete(sessionId);
      return action;
    }
    const other = [...this.playbackSessions.values()].filter(s => s.userId === account?.userId && s.sessionId !== sessionId);
    if (account && other.length >= this.streamLimit) {
      this.playbackSessions.delete(sessionId);
      return { ended:true, message:'The stream limit for this account has been reached.' };
    }
    const number = n => Number.isFinite(n) && n >= 0 ? n : 0;
    this.playbackSessions.set(sessionId, {
      ...info, sessionId, userId:account?.userId || null, profileName:account?.profileName || 'Guest',
      title:String(player.title || 'Video').slice(0,160), positionSeconds:number(player.position),
      durationSeconds:number(player.duration), status:player.paused?'paused':'playing', lastSeen:now,
      startupTimeMs:number(player.startup), bitrateKbps:number(player.bitrate), bufferingRatioPct:number(player.buffering),
      hasError:!!player.error
    });
    return action;
  }

  expireViewers(now = Date.now()) {
    for (const [id, s] of this.playbackSessions) if (now - s.lastSeen > 90000) this.playbackSessions.delete(id);
    for (const [id, a] of this.viewerActions) if (now - a.ts > 120000) this.viewerActions.delete(id);
  }

  sendMessageToSession(sessionId, message, sender = 'admin') {
    if (!this.playbackSessions.has(sessionId)) return { success:false, error:'Viewer is no longer connected.' };
    this.viewerActions.set(sessionId,{message:String(message).slice(0,1000),ts:Date.now()});
    globalEventBus.publish({
      type: 'session.message',
      actor: `admin:${sender}`,
      subject: `session:${sessionId}`,
      data: {
        sessionId,
        message,
        timestamp: new Date().toISOString()
      }
    });
    return { success: true, sessionId, message };
  }

  /**
   * Terminate stream session
   */
  terminateSession(sessionId, reason = 'Administrative termination', sender = 'admin') {
    if (this.playbackSessions.has(sessionId)) this.viewerActions.set(sessionId,{ended:true,message:reason,ts:Date.now()});
    this.playbackSessions.delete(sessionId);

    globalEventBus.publish({
      type: 'session.closed',
      actor: `admin:${sender}`,
      subject: `session:${sessionId}`,
      data: {
        sessionId,
        reason,
        closedAt: new Date().toISOString()
      }
    });

    return { success: true, sessionId, reason };
  }

  getOpenSessions() {
    this.expireViewers();
    return Array.from(this.playbackSessions.values());
  }

  /**
   * Maintenance Mode Toggle
   */
  setMaintenanceMode({ enabled, message = null, estimatedEndTime = null, actor = 'admin' }) {
    this.maintenanceConfig.enabled = Boolean(enabled);
    if (typeof message === 'string') this.maintenanceConfig.message = message;
    this.maintenanceConfig.estimatedEndTime = estimatedEndTime;
    this.maintenanceConfig.updatedAt = new Date().toISOString();
    this.maintenanceConfig.updatedBy = actor;

    this.saveSettings();
    globalEventBus.publish({
      type: 'maintenance.changed',
      actor,
      subject: 'system:maintenance',
      data: this.maintenanceConfig
    });

    return this.maintenanceConfig;
  }

  getMaintenanceConfig() {
    return this.maintenanceConfig;
  }

  /**
   * Announcements
   */
  getAnnouncements() {
    return this.announcements;
  }

  saveAnnouncement(announcement, actor = 'admin') {
    const id = announcement.id || `ann_${Date.now()}`;
    const ann = {
      ...announcement,
      id,
      enabled: announcement.enabled !== undefined ? announcement.enabled : true
    };
    const idx = this.announcements.findIndex(a => a.id === id);
    if (idx >= 0) {
      this.announcements[idx] = ann;
    } else {
      this.announcements.unshift(ann);
    }

    this.saveSettings();
    globalEventBus.publish({
      type: 'announcement.updated',
      actor,
      subject: `announcement:${id}`,
      data: ann
    });

    return ann;
  }

  deleteAnnouncement(id) {
    this.announcements = this.announcements.filter(a => a.id !== id);
    this.saveSettings();
    globalEventBus.publish({ type: 'announcement.deleted', data: { id } });
    return { success: true, id };
  }

  /**
   * Data Retention
   */
  getDataRetentionConfig() {
    let dbSizeMb = 0;
    try {
      const dbPath = path.join(process.cwd(), '.valor_data', 'valor.db');
      if (fs.existsSync(dbPath)) {
        dbSizeMb = Number((fs.statSync(dbPath).size / (1024 * 1024)).toFixed(2));
      }
    } catch {}

    return {
      ...this.dataRetentionConfig,
      estimatedStorageMb: dbSizeMb
    };
  }

  updateDataRetentionConfig(config, actor = 'admin') {
    if (config.autoPruneEnabled !== undefined) this.dataRetentionConfig.confirmed = true;
    if (config.rawLogsRetentionDays !== undefined) this.dataRetentionConfig.rawLogsRetentionDays = Number(config.rawLogsRetentionDays);
    if (config.aggregatesRetentionDays !== undefined) this.dataRetentionConfig.aggregatesRetentionDays = Number(config.aggregatesRetentionDays);
    if (config.autoPruneEnabled !== undefined) this.dataRetentionConfig.autoPruneEnabled = Boolean(config.autoPruneEnabled);

    this.saveSettings();
    globalEventBus.publish({
      type: 'config.changed',
      actor,
      subject: 'config:data_retention',
      data: this.getDataRetentionConfig()
    });

    return this.getDataRetentionConfig();
  }

  /**
   * Online Stream & Embed Providers
   */
  getEmbedProviders() {
    return this.embedProviders || [
      {
        id: 'videasy',
        name: 'Source 1',
        enabled: true,
        moviePattern: 'https://videasy.xyz/embed/movie/{id}{query}',
        tvPattern: 'https://videasy.xyz/embed/tv/{id}/{season}/{episode}{query}',
        animePattern: 'https://videasy.xyz/embed/anime/{id}/{episode}{query}',
        defaultParams: 'color=8B5CF6&nextEpisode=true&episodeSelector=true',
        allowFullscreen: true
      },
      {
        id: 'vidking',
        name: 'Source 2',
        enabled: true,
        moviePattern: 'https://www.vidking.net/embed/movie/{id}{query}',
        tvPattern: 'https://www.vidking.net/embed/tv/{id}/{season}/{episode}{query}',
        animePattern: 'https://www.vidking.net/embed/movie/{id}{query}',
        defaultParams: 'color=e50914&autoPlay=true&nextEpisode=true&episodeSelector=true',
        allowFullscreen: true
      },
      {
        id: 'vidlink',
        name: 'Source 3',
        enabled: true,
        moviePattern: 'https://vidlink.pro/movie/{id}{query}',
        tvPattern: 'https://vidlink.pro/tv/{id}/{season}/{episode}{query}',
        animePattern: 'https://vidlink.pro/movie/{id}{query}',
        defaultParams: 'primaryColor=e50914&secondaryColor=8b5cf6&autoplay=false',
        allowFullscreen: true
      },
      {
        id: 'vidsrc',
        name: 'Source 4',
        enabled: true,
        moviePattern: 'https://vidsrc.me/embed/movie?tmdb={id}',
        tvPattern: 'https://vidsrc.me/embed/tv?tmdb={id}&season={season}&episode={episode}',
        animePattern: 'https://vidsrc.me/embed/movie?tmdb={id}',
        defaultParams: '',
        allowFullscreen: true
      }
    ];
  }

  saveEmbedProviders(providers, actor = 'admin') {
    if (Array.isArray(providers) && providers.length > 0) {
      this.embedProviders = providers;
      this.saveSettings();
    }
    globalEventBus.publish({
      type: 'config.changed',
      actor,
      subject: 'config:embed_providers',
      data: this.getEmbedProviders()
    });
    return this.getEmbedProviders();
  }
}

export const analyticsAndAdminManager = new AnalyticsAndAdminManager();
