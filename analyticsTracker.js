import { attribution, clientAddress } from './server/realtime/audience.js';
// ==============================================================================
// Valor Analytics & Reverse Proxy Telemetry Engine (Redis + PostgreSQL)
// ==============================================================================

import crypto from 'crypto';

/**
 * Lightweight, high-performance User-Agent and client platform parser
 */
export function parseUserAgent(ua = '') {
  const uaLower = ua.toLowerCase();

  // 1. Device Type
  let device = 'Desktop';
  if (/ipad|tablet|(android(?!.*mobile))/i.test(ua)) {
    device = 'Tablet';
  } else if (/mobi|iphone|ipod|android.*mobile|blackberry|iemobile|opera mini/i.test(uaLower)) {
    device = 'Mobile';
  }

  // 2. Browser
  let browser = 'Unknown';
  if (ua.includes('Brave')) {
    browser = 'Brave';
  } else if (ua.includes('Edg/') || ua.includes('Edge/')) {
    browser = 'Edge';
  } else if (ua.includes('OPR/') || ua.includes('Opera/')) {
    browser = 'Opera';
  } else if (ua.includes('Chrome/') || ua.includes('CriOS/')) {
    // Note: Brave often has Chrome in UA, but if navigator.brave is used or Brave token exists
    browser = ua.includes('Brave') ? 'Brave' : 'Chrome';
  } else if (ua.includes('Firefox/') || ua.includes('FxiOS/')) {
    browser = 'Firefox';
  } else if (ua.includes('Safari/') && !ua.includes('Chrome/')) {
    browser = 'Safari';
  } else if (ua.includes('curl') || ua.includes('Postman')) {
    browser = 'API Client';
  }

  // 3. Operating System
  let os = 'Unknown';
  if (/iphone|ipad|ipod/i.test(ua)) {
    os = 'iOS';
  } else if (/macintosh|mac os x/i.test(ua)) {
    os = 'macOS';
  } else if (/windows nt/i.test(ua)) {
    os = 'Windows';
  } else if (/android/i.test(ua)) {
    os = 'Android';
  } else if (/linux/i.test(ua)) {
    os = 'Linux';
  }

  return { browser, os, device };
}

/**
 * Normalizes IP address handling reverse proxies and local addresses
 */
export const extractClientIp = clientAddress;

// A random browser installation separates otherwise identical clients behind NAT.
// Keep version numbers and addresses out of the stable identifier.
export function identifyBrowser(req,res,store) {
  const cookies=req.headers.cookie || '';
  let seed=cookies.match(/(?:^|;\s*)valor_dev_browser=([a-f0-9]{64})(?:;|$)/)?.[1];
  if (!seed) {
    seed=crypto.randomBytes(32).toString('hex');
    res.setHeader('Set-Cookie', 'valor_dev_browser='+seed+'; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000');
  }
  const {browser,os,device}=parseUserAgent(req.headers['user-agent']);
  const hash=parts=>crypto.createHash('sha256').update(JSON.stringify(parts)).digest('hex').slice(0,32);
  const deviceId='dev_'+hash([seed,browser,os,device]);
  const key=cookies.match(/(?:^|;\s*)valor_dev_(?:profile|session)=([^;]+)/)?.[1];
  const profile=store.devProfiles?.get(key);
  const account=profile?.expiresAt>Date.now()?profile:null;
  const sessionId='sess_'+hash([deviceId,account?.userId || null,new Date().toISOString().slice(0,10)]);
  return {deviceId,sessionId,account};
}

/**
 * Formats byte counts into human-readable strings (KB, MB, GB)
 */
export function formatBytes(bytes) {
  const b = parseInt(bytes, 10) || 0;
  if (b === 0) return '0 B';
  const k = 1024;
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = Math.floor(Math.log(b) / Math.log(k));
  return parseFloat((b / Math.pow(k, i)).toFixed(2)) + ' ' + sizes[i];
}

/**
 * Formats seconds into human-readable duration (e.g. "1h 12m 45s")
 */
export function formatDuration(seconds) {
  const s = Math.max(0, Math.floor(seconds || 0));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  const remSec = s % 60;
  if (m < 60) return `${m}m ${remSec}s`;
  const h = Math.floor(m / 60);
  const remMin = m % 60;
  return `${h}h ${remMin}m`;
}

/**
 * Creates the Reverse Proxy & Telemetry Middleware
 */
export function createReverseProxyTelemetry(dataStore) {
  return function analyticsMiddleware(req, res, next) {
    const startTime = Date.now();
    const ip = req.valorIp || extractClientIp(req, dataStore.proxyConfig);
    const userAgent = req.headers['user-agent'] || 'Unknown';
    const { browser, os, device } = parseUserAgent(userAgent);

    // Immediate security rejection for administratively blocked IPs
    if (dataStore && dataStore._blockedIpsCache && dataStore._blockedIpsCache.has(ip)) {
      res.writeHead(403, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ error: 'Access Denied', message: 'Your IP address has been administratively blocked.' }));
      return;
    }

    req.viewer=identifyBrowser(req,res,dataStore);
    const {deviceId,sessionId,account}=req.viewer;
    let parsedUrl;
    try {
      parsedUrl = new URL(req.url, 'http://localhost');
    } catch (e) {
      parsedUrl = { pathname: req.url || '/', searchParams: new URLSearchParams() };
    }

    // Set response headers and cookie so browser maintains its device identity
    res.setHeader('X-Valor-Session', sessionId);
    res.setHeader('X-Device-Id', deviceId);
    const path = parsedUrl.pathname || '/';
    const { page, host, isEmbed, referer } = attribution(req, parsedUrl, dataStore.proxyConfig);
    if (path.startsWith('/api/admin/') || path.startsWith('/users/admin/') ||
        path === '/admin/stream' || path === '/api/system/notices' || path === '/api/telemetry/heartbeat' ||
        path === '/api/webhook' || path === '/api/webhook/visitor') return next?.();

    // Track response bytes
    let bytesSent = 0;
    const originalWrite = res.write;
    const originalEnd = res.end;

    res.write = function (chunk, encoding, callback) {
      if (chunk) {
        bytesSent += Buffer.isBuffer(chunk) ? chunk.length : Buffer.byteLength(chunk, encoding);
      }
      return originalWrite.apply(res, arguments);
    };

    res.end = function (chunk, encoding, callback) {
      if (chunk) {
        bytesSent += Buffer.isBuffer(chunk) ? chunk.length : Buffer.byteLength(chunk, encoding);
      }
      return originalEnd.apply(res, arguments);
    };

    // When request finishes, report asynchronously to DataStore (Redis + Postgres)
    res.on('finish', () => {
      const latencyMs = Date.now() - startTime;
      const method = req.method;
      const statusCode = res.statusCode;

      const {userId=null,profileName=null}=account || {};

      // Ignore telemetry self-polling requests to keep metrics clean
      if (path.startsWith('/api/admin/') || path.startsWith('/api/telemetry/heartbeat')) {
        return;
      }

      dataStore.recordRequest({
        sessionId,
        deviceId,
        ip,
        userAgent,
        browser,
        os,
        device,
        path,
        method,
        statusCode,
        bytesTransferred: bytesSent,
        latencyMs,
        userId,
        profileName,
        page, host, referer,
        isEmbed
      }).catch(err => {
        // Non-blocking error handling
      });
    });

    if (typeof next === 'function') {
      next();
    }
  };
}
