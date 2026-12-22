// ==============================================================================
// Valor GeoIP & Reverse DNS Intelligence Engine
// ==============================================================================

import geoip from 'geoip-lite';
const regions = new Intl.DisplayNames(['en'], {type:'region'});

// In-memory cache for fast, zero-latency lookups
const ipCache = new Map();
const CACHE_TTL_MS = 24 * 60 * 60 * 1000; // 24 hours

export function getFlagEmoji(countryCode) {
  if (!countryCode || countryCode === 'LOCAL' || countryCode === 'UN') return '🌐';
  try {
    const code = countryCode.toUpperCase();
    if (code.length !== 2) return '🌐';
    const codePoints = code.split('').map(char => 127397 + char.charCodeAt(0));
    return String.fromCodePoint(...codePoints);
  } catch (e) {
    return '🌐';
  }
}

export function isPrivateOrLocalIp(ip) {
  if (!ip) return true;
  const clean = ip.replace(/^::ffff:/, '').trim();
  if (clean === '127.0.0.1' || clean === '::1' || clean === 'localhost') return true;
  if (clean.startsWith('10.') || clean.startsWith('192.168.') || clean.startsWith('169.254.')) return true;
  if (/^172\.(1[6-9]|2[0-9]|3[0-1])\./.test(clean)) return true;
  if (clean.startsWith('fc') || clean.startsWith('fd') || clean.startsWith('fe80:')) return true;
  return false;
}

/**
 * Resolves Geolocation and Reverse DNS for a given IP address
 * @param {string} rawIp 
 * @returns {Promise<{ip: string, country: string, countryCode: string, flag: string, city: string, region: string, isp: string, org: string, lat: number, lon: number, reverseDns: string}>}
 */
export async function lookupIpIntelligence(rawIp, enabled = true) {
  if (!enabled) return { ip: rawIp, country: 'Disabled', countryCode: 'UN', city: '', region: '', isp: '', reverseDns: '', flag: '🌐' };
  if (!rawIp) {
    return {
      ip: '127.0.0.1',
      country: 'Localhost',
      countryCode: 'LOCAL',
      flag: '💻',
      city: 'Local Machine',
      region: 'Loopback',
      isp: 'Internal / Local',
      org: 'Local Network',
      lat: 0,
      lon: 0,
      reverseDns: 'localhost'
    };
  }

  const ip = rawIp.replace(/^::ffff:/, '').trim();

  // Check in-memory cache
  const cached = ipCache.get(ip);
  if (cached && (Date.now() - cached.timestamp < CACHE_TTL_MS)) {
    return cached.data;
  }

  // Handle local / private addresses
  if (isPrivateOrLocalIp(ip)) {
    const localData = {
      ip,
      country: 'Local Network',
      countryCode: 'LOCAL',
      flag: '🏠',
      city: 'Private Subnet',
      region: 'Local Lan',
      isp: 'Internal Subnet',
      org: 'Localhost',
      lat: 0,
      lon: 0,
      reverseDns: 'localhost'
    };
    ipCache.set(ip, { timestamp: Date.now(), data: localData });
    return localData;
  }

  const match = geoip.lookup(ip);
  const countryCode = match?.country || 'UN';
  const result = {
    ip, countryCode, country: countryCode === 'UN' ? 'Unknown' : regions.of(countryCode),
    flag: getFlagEmoji(countryCode), city: match?.city || 'Unknown',
    region: match?.region || '', lat: match?.ll?.[0] || 0, lon: match?.ll?.[1] || 0,
    isp: '', org: '', reverseDns: ''
  };
  if (ipCache.size >= 4096) ipCache.delete(ipCache.keys().next().value);
  ipCache.set(ip, { timestamp: Date.now(), data: result });
  return result;
}
