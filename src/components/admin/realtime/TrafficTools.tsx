import React, { useState } from 'react';
import { 
  Filter, 
  Search, 
  Copy, 
  Check, 
  Download, 
  Eye, 
  X, 
  Terminal, 
  TrendingUp, 
  ArrowUpDown,
  AlertTriangle
} from 'lucide-react';
import { LiveTable, type ColumnDef } from './LiveTable';

interface TrafficRow {
  id: string;
  method: string;
  path: string;
  status: number;
  latencyMs: number;
  bytes: number;
  ip: string;
  source: string;
  referer?: string;
  country?: string;
  city?: string;
  timestamp: string;
  userAgent?: string;
  headers?: any;
  body?: any;
}

interface TrafficToolsProps {
  token: string;
  logs: TrafficRow[];
  bufferedCount?: number;
  isPaused?: boolean;
  onTogglePause?: () => void;
  onApplyBuffer?: () => void;
  onApplyBuffered?: () => void;
  onCopy?: (text: string, id: string) => void;
}

export const TrafficTools: React.FC<TrafficToolsProps> = ({
  logs, token,
  bufferedCount = 0,
  isPaused = false,
  onTogglePause,
  onApplyBuffer,
  onApplyBuffered
}) => {
  const handleApply = onApplyBuffer || onApplyBuffered;
  const [selectedRow, setSelectedRow] = useState<TrafficRow | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [filterCategory, setFilterCategory] = useState<'all' | 'Website' | 'Embed' | 'media' | 'api' | 'errors'>('all');
  const [compareMode, setCompareMode] = useState(false);

  const [compare, setCompare] = useState<Array<{label:string;today:number;yesterday:number}>>([]);
  const [compareError, setCompareError] = useState(false);
  React.useEffect(() => {
    if (!compareMode) return;
    const controller = new AbortController();
    setCompareError(false);
    fetch('/api/admin/traffic-comparison',{signal:controller.signal,headers:{'x-admin-token':token}})
      .then(async res=>{if (!res.ok) throw Error(); setCompare(await res.json());})
      .catch(()=>{if(!controller.signal.aborted)setCompareError(true)});
    return ()=>controller.abort();
  },[compareMode,token]);
  const filteredLogs = logs.filter(l => {
    if (filterCategory === 'Website' || filterCategory === 'Embed') return l.source === filterCategory;
    if (filterCategory === 'errors') return l.status >= 400;
    if (filterCategory === 'media') return l.path.includes('.m3u8') || l.path.includes('.ts') || l.path.includes('/proxy-media');
    if (filterCategory === 'api') return l.path.startsWith('/api/');
    return true;
  });

  const generateCurl = (row: TrafficRow) => {
    const origin = window.location.origin;
    return `curl -X ${row.method} "${origin}${row.path}" \\\n  -H "User-Agent: ${row.userAgent || 'Valor-Client'}" \\\n  -H "X-Client-IP: ${row.ip}"`;
  };

  const handleCopyCurl = (row: TrafficRow) => {
    const cmd = generateCurl(row);
    navigator.clipboard.writeText(cmd);
    setCopiedId(row.id);
    setTimeout(() => setCopiedId(null), 2500);
  };

  const columns: ColumnDef<TrafficRow>[] = [
    {
      key: 'timestamp',
      header: 'Time',
      width: '100px',
      render: r => <span style={{ color: 'var(--text-3)' }}>{new Date(r.timestamp).toLocaleTimeString()}</span>
    },
    {
      key: 'method',
      header: 'Method',
      width: '80px',
      render: r => (
        <span style={{
          background: r.method === 'GET' ? 'rgba(140, 169, 238, 0.15)' : (r.method === 'POST' ? 'rgba(134, 205, 166, 0.15)' : 'rgba(227, 189, 122, 0.15)'),
          color: r.method === 'GET' ? 'var(--accent)' : (r.method === 'POST' ? 'var(--success)' : 'var(--warning)'),
          padding: '2px 6px',
          borderRadius: '4px',
          fontWeight: 700,
          fontSize: '0.72rem'
        }}>
          {r.method}
        </span>
      )
    },
    {
      key: 'path',
      header: 'Path',
      render: r => (
        <div style={{ maxWidth: '340px', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }} title={r.path}>
          <code>{r.path}</code>
        </div>
      )
    },
    {
      key: 'status',
      header: 'Status',
      width: '80px',
      render: r => {
        const isErr = r.status >= 400;
        return (
          <span style={{
            color: isErr ? 'var(--danger)' : 'var(--success)',
            fontWeight: 700
          }}>
            {r.status}
          </span>
        );
      }
    },
    {
      key: 'latencyMs',
      header: 'Latency',
      width: '90px',
      render: r => (
        <span style={{ color: r.latencyMs > 500 ? 'var(--warning)' : 'var(--text-2)' }}>
          {r.latencyMs} ms
        </span>
      )
    },
    {
      key: 'source', header:'Source', width:'90px',
      render:r=><span style={{color:r.source==='Embed'?'#21bba6':'var(--accent)'}}>{r.source}</span>
    },
    {
      key: 'ip',
      header: 'Client IP / Geo',
      render: r => (
        <span style={{ color: 'var(--text-3)', fontSize: '0.78rem' }}>
          <code>{r.ip}</code> {[r.city,r.country].filter(Boolean).join(', ')}
        </span>
      )
    },
    {
      key: 'actions',
      header: 'cURL',
      sortable: false,
      width: '90px',
      render: r => (
        <button data-variant="outline"
          onClick={e => {
            e.stopPropagation();
            handleCopyCurl(r);
          }}
          title="Copy as cURL command"
          className="va-btn"
        >
          {copiedId === r.id ? <Check size={12} /> : <Terminal size={12} />}
          <span>{copiedId === r.id ? 'Copied' : 'cURL'}</span>
        </button>
      )
    }
  ];

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '16px' }}>
      {/* Category Pills & Range Comparison Toggle */}
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: '10px' }}>
        <div style={{ display: 'flex', flexWrap:'wrap', gap: '6px' }}>
          {[
            { id: 'all', label: 'All Requests' },
            { id:'Website',label:'Website' },
            { id:'Embed',label:'Embed' },
            { id: 'media', label: 'Media' },
            { id: 'api', label: 'API' },
            { id: 'errors', label: 'HTTP errors' }
          ].map(c => (
            <button
              key={c.id}
              onClick={() => setFilterCategory(c.id as any)}
              style={{
                background: filterCategory === c.id ? 'var(--accent)' : 'var(--surface-2)',
                color: filterCategory === c.id ? 'var(--on-accent)' : 'var(--text-2)',
                border: '1px solid var(--border)',
                padding: '5px 12px',
                borderRadius: 'var(--radius-sm)',
                fontSize: '0.78rem',
                fontWeight: 600,
                cursor: 'pointer'
              }}
            >
              {c.label}
            </button>
          ))}
        </div>

        <button
          onClick={() => setCompareMode(prev => !prev)}
          style={{
            display: 'inline-flex',
            alignItems: 'center',
            gap: '6px',
            background: compareMode ? 'var(--accent-soft)' : 'var(--surface-2)',
            color: compareMode ? 'var(--accent)' : 'var(--text-2)',
            border: `1px solid ${compareMode ? 'var(--accent)' : 'var(--border)'}`,
            padding: '5px 12px',
            borderRadius: 'var(--radius-sm)',
            fontSize: '0.78rem',
            fontWeight: 600,
            cursor: 'pointer'
          }}
        >
          <TrendingUp size={14} />
          <span>{compareMode ? 'Today vs yesterday · UTC' : 'Compare Time Ranges'}</span>
        </button>
      </div>

      {/* Comparison Drawer Banner */}
      {compareMode && (
        <div style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 240px), 1fr))',
          gap: '12px',
          background: 'var(--surface-2)',
          border: '1px solid var(--border)',
          borderRadius: 'var(--radius-md)',
          padding: '14px 18px',
          fontSize: '0.8rem'
        }}>
          {compareError ? <span>Comparison unavailable</span> : compare.length ? compare.map(stat=>
            <div key={stat.label}><small>{stat.label} · all requests</small><div>Today {stat.today.toLocaleString()} · Yesterday {stat.yesterday.toLocaleString()}</div></div>
          ) : <span>Loading comparison…</span>}
        </div>
      )}

      {/* Live Table with Search, Buffer, Column Picker, Row Detail Drawer */}
      <LiveTable
        columns={columns}
        data={filteredLogs}
        bufferedCount={bufferedCount}
        isPaused={isPaused}
        onTogglePause={onTogglePause}
        onApplyBuffer={onApplyBuffer}
        getRowId={r => r.id}
        searchPlaceholder="Filter traffic by URL path, IP, or status code…"
        renderRowDetail={(row: TrafficRow) => (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '14px', fontSize: '0.82rem' }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
              <span style={{
                background: 'var(--surface-2)',
                color: 'var(--accent)',
                padding: '3px 8px',
                borderRadius: '4px',
                fontWeight: 700
              }}>
                {row.method} {row.status}
              </span>
              <span style={{ color: 'var(--text-3)' }}>{new Date(row.timestamp).toLocaleString()}</span>
            </div>

            <div>
              <span style={{ fontWeight: 600, color: 'var(--text-2)' }}>Request URL:</span>
              <pre style={{
                background: 'var(--surface-2)',
                padding: '8px',
                borderRadius: '6px',
                color: 'var(--text-1)',
                overflowX: 'auto',
                fontSize: '0.78rem'
              }}>
                {row.path}
              </pre>
            </div>

            <div>
              <span style={{ fontWeight: 600, color: 'var(--text-2)' }}>Client Context:</span>
              <div style={{ background: 'var(--surface-2)', padding: '10px', borderRadius: '6px', display: 'flex', flexDirection: 'column', gap: '4px' }}>
                <div>Source: {row.source} · {row.referer || 'No referring site'}</div>
                <div>Location: {[row.city,row.country].filter(Boolean).join(', ') || 'Unknown'}</div>
                <div>IP: <code>{row.ip}</code></div>
                <div>User-Agent: <code>{row.userAgent || 'Valor Web-Player'}</code></div>
                <div>Duration: {row.latencyMs} ms</div>
                <div>Bytes Transferred: {(row.bytes / 1024).toFixed(1)} KB</div>
              </div>
            </div>

            <div>
              <span style={{ fontWeight: 600, color: 'var(--text-2)' }}>cURL Command:</span>
              <pre style={{
                background: 'var(--surface-2)',
                padding: '10px',
                borderRadius: '6px',
                fontSize: '0.74rem',
                color: 'var(--accent)',
                overflowX: 'auto'
              }}>
                {generateCurl(row)}
              </pre>
            </div>
          </div>
        )}
      />
    </div>
  );
};
