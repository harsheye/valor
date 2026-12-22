import { Dialog } from './Controls';
import React, { useState } from 'react';
import { 
  Share2, 
  Plus, 
  Trash2, 
  Edit3, 
  Zap, 
  CheckCircle2, 
  AlertTriangle, 
  Clock, 
  Send, 
  Copy, 
  Check, 
  ExternalLink, 
  RefreshCw,
  Code,
  Lock,
  Eye,
  X,
  Radio,
  Activity
} from 'lucide-react';

export interface Webhook {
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

export interface WebhookDelivery {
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

interface WebhooksTabProps {
  webhooks: Webhook[];
  deliveries: WebhookDelivery[];
  onCreateWebhook: (data: { name: string; url: string; secret?: string; events: string[]; enabled: boolean }) => Promise<boolean>;
  onUpdateWebhook: (id: string, data: any) => Promise<boolean>;
  onDeleteWebhook: (id: string) => Promise<void>;
  onTestWebhook: (id: string) => Promise<any>;
  onRefresh: () => void;
  refreshing: boolean;
  copiedId: string | null;
  onCopy: (text: string, id: string) => void;
}

const AVAILABLE_EVENTS = [
  { id:'request.logged',label:'request.logged',desc:'Send live request logs, including visitor IP and device metadata. High volume.' },
  { id: 'alert.triggered', label: 'alert.triggered', desc: 'Alerts with the webhook channel enabled' },
  { id: 'maintenance.changed', label: 'maintenance.changed', desc: 'Changes to maintenance mode' },
  { id: 'visitor.new', label: 'visitor.new', desc: 'Triggered when a new visitor device is first detected' },
  { id: 'visitor.session_start', label: 'visitor.session_start', desc: 'Triggered when any visitor session starts' },
  { id: 'traffic.alert', label: 'traffic.alert', desc: 'Triggered on 5xx HTTP server errors or rate anomalies' },
  { id: 'embed.stream_started', label: 'embed.stream_started', desc: 'Triggered when an external site streams media' },
  { id: 'admin.login', label: 'admin.login', desc: 'Triggered on admin console authentication' },
  { id: 'security.ip_blocked', label: 'security.ip_blocked', desc: 'Triggered when an IP address is blocked' }
];

export const WebhooksTab: React.FC<WebhooksTabProps> = ({
  webhooks,
  deliveries,
  onCreateWebhook,
  onUpdateWebhook,
  onDeleteWebhook,
  onTestWebhook,
  onRefresh,
  refreshing,
  copiedId,
  onCopy
}) => {
  const [modalOpen, setModalOpen] = useState<boolean>(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [formData, setFormData] = useState<{
    name: string;
    url: string;
    secret: string;
    events: string[];
    enabled: boolean;
  }>({
    name: '',
    url: '',
    secret: '',
    events: ['visitor.new', 'traffic.alert'],
    enabled: true
  });

  const [testingId, setTestingId] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<any | null>(null);
  const [selectedPayloadModal, setSelectedPayloadModal] = useState<WebhookDelivery | null>(null);

  const totalDeliveries = webhooks.reduce((acc, w) => acc + (w.totalDeliveries || 0), 0);
  const failedDeliveries = webhooks.reduce((acc, w) => acc + (w.failedDeliveries || 0), 0);
  const successRate = totalDeliveries > 0 ? Math.round(((totalDeliveries - failedDeliveries) / totalDeliveries) * 100) : 100;

  const openCreateModal = () => {
    setEditingId(null);
    setFormData({
      name: '',
      url: '',
      secret: '',
      events: ['visitor.new', 'traffic.alert', 'embed.stream_started'],
      enabled: true
    });
    setModalOpen(true);
  };

  const openEditModal = (wh: Webhook) => {
    setEditingId(wh.id);
    setFormData({
      name: wh.name,
      url: wh.url,
      secret: wh.secret || '',
      events: wh.events || ['*'],
      enabled: wh.enabled
    });
    setModalOpen(true);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!formData.url.trim()) return;

    if (editingId) {
      if (!await onUpdateWebhook(editingId, formData)) return;
    } else {
      if (!await onCreateWebhook(formData)) return;
    }
    setModalOpen(false);
  };

  const handleTest = async (id: string) => {
    setTestingId(id);
    setTestResult(null);
    try {
      const res = await onTestWebhook(id);
      setTestResult({ id, ...res });
    } catch (e: any) {
      setTestResult({ id, status: 'failed', responseBody: e.message });
    } finally {
      setTestingId(null);
    }
  };

  const toggleEvent = (eventId: string) => {
    if (formData.events.includes(eventId)) {
      setFormData({ ...formData, events: formData.events.filter(e => e !== eventId) });
    } else {
      setFormData({ ...formData, events: [...formData.events, eventId] });
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '1.5rem' }}>
      
      {/* KPI Ribbon */}
      <div style={{
        display: 'grid',
        gridTemplateColumns: 'repeat(auto-fit, minmax(min(100%, 210px), 1fr))',
        gap: '0.85rem'
      }}>
        {/* Total Webhooks */}
        <div className="va-panel">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span style={{ fontSize: '13px', color: 'var(--text-2)', fontWeight: 550 }}>
              Configured Webhooks
            </span>
            <Share2 size={16} color="var(--accent)" />
          </div>
          <div style={{ fontSize: '1.75rem', fontWeight: 700, color: 'var(--text-1)', margin: '6px 0 2px' }}>
            {webhooks.length} <span style={{ fontSize: '0.9rem', fontWeight: 500, color: 'var(--text-3)' }}>endpoints</span>
          </div>
          <span style={{ fontSize: '0.74rem', color: 'var(--text-3)' }}>
            {webhooks.filter(w => w.enabled).length} active event dispatchers
          </span>
        </div>

        {/* Deliveries */}
        <div className="va-panel">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span style={{ fontSize: '13px', color: 'var(--text-2)', fontWeight: 550 }}>
              Total Event Deliveries
            </span>
            <Send size={16} color="var(--success)" />
          </div>
          <div style={{ fontSize: '1.75rem', fontWeight: 700, color: 'var(--success)', margin: '6px 0 2px' }}>
            {totalDeliveries.toLocaleString()}
          </div>
          <span style={{ fontSize: '0.74rem', color: 'var(--text-3)' }}>
            HTTP POST dispatches sent
          </span>
        </div>

        {/* Success Rate */}
        <div className="va-panel">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span style={{ fontSize: '13px', color: 'var(--text-2)', fontWeight: 550 }}>
              Delivery Success Rate
            </span>
            <CheckCircle2 size={16} color="var(--warning)" />
          </div>
          <div style={{ fontSize: '1.75rem', fontWeight: 700, color: 'var(--warning)', margin: '6px 0 2px' }}>
            {successRate}%
          </div>
          <span style={{ fontSize: '0.74rem', color: 'var(--text-3)' }}>
            {failedDeliveries} failed attempts
          </span>
        </div>

        {/* Real-time Subscriptions */}
        <div className="va-panel">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span style={{ fontSize: '13px', color: 'var(--text-2)', fontWeight: 550 }}>
              Supported Topics
            </span>
            <Zap size={16} color="var(--accent)" />
          </div>
          <div style={{ fontSize: '1.75rem', fontWeight: 700, color: 'var(--accent)', margin: '6px 0 2px' }}>
            6 Events
          </div>
          <span style={{ fontSize: '0.74rem', color: 'var(--text-3)' }}>
            HMAC-SHA256 authenticated
          </span>
        </div>
      </div>

      {/* Main Webhooks List Card */}
      <div className="va-panel va-flush" style={{overflow: 'hidden'}}>
        
        {/* Header */}
        <div style={{
          padding: '1.25rem 1.5rem',
          borderBottom: '1px solid rgba(255, 255, 255, 0.08)',
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          flexWrap: 'wrap',
          gap: '12px'
        }}>
          <div>
            <h3 style={{ margin: 0, fontSize: '1.05rem', fontWeight: 600, color: 'var(--text-1)' }}>
              Webhooks & Event Notifications
            </h3>
            <p style={{ margin: '3px 0 0', color: 'var(--text-3)', fontSize: '0.78rem' }}>
              Broadcast events to Discord, Slack, Zapier, or your backend whenever visitors arrive, stream video, or errors occur.
            </p>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <button data-variant="primary"
              onClick={openCreateModal}
              className="va-btn"
            >
              <Plus size={15} />
              Add Webhook
            </button>

            <button data-variant="outline" aria-label="Refresh" title="Refresh"
              onClick={onRefresh}
              disabled={refreshing}
              className="va-btn"
            >
              <RefreshCw size={14} className={refreshing ? 'spinning' : ''} />
            </button>
          </div>
        </div>

        {/* Test Result Toast Banner if any */}
        {testResult && (
          <div style={{
            margin: '1rem 1.5rem 0',
            padding: '10px 14px',
            borderRadius: '8px',
            backgroundColor: testResult.status === 'success' ? 'rgba(34, 197, 94, 0.12)' : 'rgba(239, 68, 68, 0.12)',
            border: `1px solid ${testResult.status === 'success' ? 'rgba(34, 197, 94, 0.3)' : 'rgba(239, 68, 68, 0.3)'}`,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: '10px'
          }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
              {testResult.status === 'success' ? <CheckCircle2 size={16} color="var(--success)" /> : <AlertTriangle size={16} color="var(--danger)" />}
              <span style={{ fontSize: '0.82rem', color: testResult.status === 'success' ? 'var(--success)' : 'var(--danger)', fontWeight: 600 }}>
                {testResult.status === 'success' ? `Ping Delivered Successfully (HTTP ${testResult.statusCode}) in ${testResult.latencyMs}ms!` : `Ping Delivery Failed: ${testResult.responseBody || 'Endpoint unreachable'}`}
              </span>
            </div>
            <button aria-label="Close" title="Close"
              onClick={() => setTestResult(null)}
              style={{ background: 'none', border: 'none', color: 'var(--text-3)', cursor: 'pointer', padding: 0 }}
            >
              <X size={14} />
            </button>
          </div>
        )}

        {/* Webhooks List */}
        {webhooks.length === 0 ? (
          <div style={{
            padding: '4rem 2rem',
            textAlign: 'center',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            gap: '12px'
          }}>
            <Share2 size={44} color="var(--text-3)" />
            <h4 style={{ margin: 0, fontSize: '1rem', color: 'var(--text-1)' }}>
              No Webhooks Configured
            </h4>
            <p style={{ margin: 0, color: 'var(--text-3)', fontSize: '0.82rem', maxWidth: '380px' }}>
              Create your first webhook to receive instant notifications in Slack, Discord, or your application whenever visitors access the dashboard or video streams.
            </p>
            <button data-variant="primary"
              onClick={openCreateModal}
              className="va-btn" style={{marginTop: '8px'}}
            >
              Create First Webhook
            </button>
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column' }}>
            {webhooks.map((wh) => {
              const isTesting = testingId === wh.id;
              return (
                <div
                  key={wh.id}
                  style={{
                    padding: '1.25rem 1.5rem',
                    borderBottom: '1px solid rgba(255, 255, 255, 0.05)',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: '10px'
                  }}
                >
                  <div style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    flexWrap: 'wrap',
                    gap: '10px'
                  }}>
                    <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
                      <div style={{
                        width: '36px',
                        height: '36px',
                        borderRadius: '8px',
                        backgroundColor: wh.enabled ? 'rgba(34, 197, 94, 0.12)' : 'rgba(148, 163, 184, 0.1)',
                        border: wh.enabled ? '1px solid rgba(34, 197, 94, 0.3)' : '1px solid rgba(148, 163, 184, 0.2)',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        color: wh.enabled ? 'var(--success)' : 'var(--text-3)'
                      }}>
                        <Zap size={18} />
                      </div>

                      <div>
                        <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                          <span style={{ fontSize: '0.94rem', fontWeight: 600, color: 'var(--text-1)' }}>
                            {wh.name}
                          </span>
                          <span style={{
                            padding: '1px 7px',
                            borderRadius: '10px',
                            fontSize: '0.68rem',
                            fontWeight: 600,
                            backgroundColor: wh.enabled ? 'rgba(34, 197, 94, 0.15)' : 'rgba(148, 163, 184, 0.15)',
                            color: wh.enabled ? 'var(--success)' : 'var(--text-3)'
                          }}>
                            {wh.enabled ? 'Active' : 'Disabled'}
                          </span>
                        </div>
                        <div style={{ display: 'flex', alignItems: 'center', gap: '6px', marginTop: '3px' }}>
                          <span style={{ fontFamily: 'monospace', fontSize: '0.78rem', color: 'var(--text-3)' }}>
                            {wh.url}
                          </span>
                          <button
                            onClick={() => onCopy(wh.url, `wh-url-${wh.id}`)}
                            style={{ background: 'none', border: 'none', color: copiedId === `wh-url-${wh.id}` ? 'var(--success)' : 'var(--text-3)', cursor: 'pointer', padding: 0 }}
                          >
                            {copiedId === `wh-url-${wh.id}` ? <Check size={12} /> : <Copy size={12} />}
                          </button>
                        </div>
                      </div>
                    </div>

                    {/* Quick Stats & Actions */}
                    <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
                      <div style={{ textAlign: 'right', marginRight: '6px' }}>
                        <div style={{ fontSize: '0.68rem', color: 'var(--text-3)', textTransform: 'uppercase' }}>Deliveries</div>
                        <div style={{ fontSize: '0.86rem', fontWeight: 600, color: 'var(--text-1)' }}>
                          {wh.totalDeliveries || 0} sent ({wh.failedDeliveries || 0} failed)
                        </div>
                      </div>

                      {/* Test Ping Button */}
                      <button
                        onClick={() => handleTest(wh.id)}
                        disabled={isTesting}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          gap: '5px',
                          padding: '6px 12px',
                          borderRadius: '8px',
                          border: '1px solid rgba(56, 189, 248, 0.3)',
                          backgroundColor: 'rgba(56, 189, 248, 0.12)',
                          color: 'var(--accent)',
                          fontSize: '0.76rem',
                          fontWeight: 600,
                          cursor: isTesting ? 'not-allowed' : 'pointer'
                        }}
                      >
                        <Zap size={13} className={isTesting ? 'spinning' : ''} />
                        {isTesting ? 'Sending Ping...' : 'Test Ping'}
                      </button>

                      {/* Edit Button */}
                      <button data-variant="outline"
                        onClick={() => openEditModal(wh)}
                        className="va-btn"
                        title="Edit Webhook"
                      >
                        <Edit3 size={13} />
                      </button>

                      {/* Delete Button */}
                      <button
                        onClick={() => {
                          if (window.confirm(`Delete webhook "${wh.name}"?`)) {
                            onDeleteWebhook(wh.id);
                          }
                        }}
                        style={{
                          padding: '6px 10px',
                          borderRadius: '8px',
                          border: '1px solid rgba(239, 68, 68, 0.25)',
                          backgroundColor: 'rgba(239, 68, 68, 0.08)',
                          color: 'var(--danger)',
                          fontSize: '0.76rem',
                          cursor: 'pointer'
                        }}
                        title="Delete Webhook"
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  </div>

                  {/* Subscribed Events Pills */}
                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                    <span style={{ fontSize: '0.72rem', color: 'var(--text-3)' }}>Subscribed to:</span>
                    {(wh.events || []).map((ev, i) => (
                      <span key={i} style={{
                        padding: '2px 7px',
                        borderRadius: '6px',
                        backgroundColor: 'rgba(56, 189, 248, 0.1)',
                        border: '1px solid rgba(56, 189, 248, 0.2)',
                        color: 'var(--accent)',
                        fontFamily: 'monospace',
                        fontSize: '0.72rem'
                      }}>
                        {ev}
                      </span>
                    ))}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Deliveries History Card */}
      <div className="va-panel va-flush" style={{overflow: 'hidden'}}>
        <div style={{
          padding: '1.25rem 1.5rem',
          borderBottom: '1px solid rgba(255, 255, 255, 0.08)',
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center'
        }}>
          <div>
            <h4 style={{ margin: 0, fontSize: '0.95rem', fontWeight: 600, color: 'var(--text-1)' }}>
              Recent Webhook Deliveries & Status Logs
            </h4>
            <p style={{ margin: '2px 0 0', color: 'var(--text-3)', fontSize: '0.76rem' }}>
              Delivery audits with HTTP status codes and latency.
            </p>
          </div>
        </div>

        {deliveries.length === 0 ? (
          <div style={{ padding: '2.5rem', textAlign: 'center', color: 'var(--text-3)', fontSize: '0.82rem' }}>
            No webhook deliveries recorded yet. Trigger a "Test Ping" above to inspect execution.
          </div>
        ) : (
          <div style={{ overflowX: 'auto' }}>
            <table style={{ width: '100%', borderCollapse: 'collapse', textAlign: 'left', fontSize: '0.8rem' }}>
              <thead>
                <tr style={{
                  color: 'var(--text-3)',
                  borderBottom: '1px solid rgba(255, 255, 255, 0.06)',
                  fontSize: '0.7rem',
                  textTransform: 'uppercase'
                }}>
                  <th style={{ padding: '10px 14px' }}>Time</th>
                  <th style={{ padding: '10px 14px' }}>Status</th>
                  <th style={{ padding: '10px 14px' }}>Webhook Name</th>
                  <th style={{ padding: '10px 14px' }}>Event</th>
                  <th style={{ padding: '10px 14px' }}>Latency</th>
                  <th style={{ padding: '10px 14px', textAlign: 'right' }}>Payload Preview</th>
                </tr>
              </thead>
              <tbody>
                {deliveries.map((del) => (
                  <tr key={del.id} style={{ borderBottom: '1px solid rgba(255, 255, 255, 0.04)' }}>
                    <td style={{ padding: '10px 14px', color: 'var(--text-3)', fontSize: '0.76rem' }}>
                      {new Date(del.createdAt).toLocaleTimeString()}
                    </td>
                    <td style={{ padding: '10px 14px' }}>
                      <span style={{
                        padding: '2px 7px',
                        borderRadius: '6px',
                        fontSize: '0.72rem',
                        fontWeight: 600,
                        backgroundColor: del.status === 'success' ? 'rgba(34, 197, 94, 0.15)' : 'rgba(239, 68, 68, 0.15)',
                        color: del.status === 'success' ? 'var(--success)' : 'var(--danger)'
                      }}>
                        {del.status === 'success' ? `${del.statusCode || 200} OK` : `${del.statusCode || 'Failed'}`}
                      </span>
                    </td>
                    <td style={{ padding: '10px 14px', fontWeight: 600, color: 'var(--text-1)' }}>
                      {del.webhookName || 'Webhook'}
                    </td>
                    <td style={{ padding: '10px 14px' }}>
                      <span style={{ fontFamily: 'monospace', fontSize: '0.74rem', color: 'var(--accent)' }}>
                        {del.event}
                      </span>
                    </td>
                    <td style={{ padding: '10px 14px', color: 'var(--text-3)' }}>
                      {del.latencyMs}ms
                    </td>
                    <td style={{ padding: '10px 14px', textAlign: 'right' }}>
                      <button data-variant="outline"
                        onClick={() => setSelectedPayloadModal(del)}
                        className="va-btn"
                      >
                        Inspect Payload
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* Add / Edit Webhook Modal */}
      {modalOpen && (
        <Dialog label="Webhook settings" onDismiss={() => setModalOpen(false)}>
          <div style={{
            width: '100%',
            maxWidth: '540px',
            backgroundColor: 'var(--surface-1)',
            border: '1px solid var(--border)',
            borderRadius: '16px',
            boxShadow: 'var(--shadow)',
            padding: '1.5rem',
            display: 'flex',
            flexDirection: 'column',
            gap: '1.25rem'
          }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <h3 style={{ margin: 0, fontSize: '1.1rem', color: 'var(--text-1)', fontWeight: 600 }}>
                {editingId ? 'Edit Webhook Endpoint' : 'Create New Webhook Endpoint'}
              </h3>
              <button aria-label="Close" title="Close"
                onClick={() => setModalOpen(false)}
                style={{ background: 'none', border: 'none', color: 'var(--text-3)', cursor: 'pointer', padding: 0 }}
              >
                <X size={18} />
              </button>
            </div>

            <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: '1rem' }}>
              <div>
                <label style={{ fontSize: '0.78rem', color: 'var(--text-3)', fontWeight: 600, display: 'block', marginBottom: '4px' }}>
                  Webhook Name
                </label>
                <input aria-label="e.g. Discord Visitor Alerts, Slack Security Bot"
                  type="text"
                  required
                  placeholder="e.g. Discord Visitor Alerts, Slack Security Bot"
                  value={formData.name}
                  onChange={e => setFormData({ ...formData, name: e.target.value })}
                  style={{
                    width: '100%',
                    padding: '8px 12px',
                    borderRadius: '8px',
                    border: '1px solid var(--border)',
                    backgroundColor: 'var(--surface-2)',
                    color: 'var(--text-1)',
                    fontSize: '0.84rem',
                    boxSizing: 'border-box'
                  }}
                />
              </div>

              <div>
                <label style={{ fontSize: '0.78rem', color: 'var(--text-3)', fontWeight: 600, display: 'block', marginBottom: '4px' }}>
                  Target Endpoint URL (HTTPS)
                </label>
                <input aria-label="https://discord.com/api/webhooks/... or https://hooks.slack.com/..."
                  type="url"
                  required
                  placeholder="https://discord.com/api/webhooks/... or https://hooks.slack.com/..."
                  value={formData.url}
                  onChange={e => setFormData({ ...formData, url: e.target.value })}
                  style={{
                    width: '100%',
                    padding: '8px 12px',
                    borderRadius: '8px',
                    border: '1px solid var(--border)',
                    backgroundColor: 'var(--surface-2)',
                    color: 'var(--text-1)',
                    fontSize: '0.84rem',
                    boxSizing: 'border-box'
                  }}
                />
              </div>

              <div>
                <label style={{ fontSize: '0.78rem', color: 'var(--text-3)', fontWeight: 600, display: 'block', marginBottom: '4px' }}>
                  Secret Key (Optional - Signs payload with HMAC-SHA256)
                </label>
                <input aria-label="Leave empty or enter signing secret"
                  type="text"
                  placeholder="Leave empty or enter signing secret"
                  value={formData.secret}
                  onChange={e => setFormData({ ...formData, secret: e.target.value })}
                  style={{
                    width: '100%',
                    padding: '8px 12px',
                    borderRadius: '8px',
                    border: '1px solid var(--border)',
                    backgroundColor: 'var(--surface-2)',
                    color: 'var(--text-1)',
                    fontSize: '0.84rem',
                    boxSizing: 'border-box'
                  }}
                />
              </div>

              <div>
                <label style={{ fontSize: '0.78rem', color: 'var(--text-3)', fontWeight: 600, display: 'block', marginBottom: '6px' }}>
                  Events to Subscribe
                </label>
                <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
                  {AVAILABLE_EVENTS.map(ev => {
                    const isChecked = formData.events.includes('*') || formData.events.includes(ev.id);
                    return (
                      <label 
                        key={ev.id}
                        style={{
                          display: 'flex',
                          alignItems: 'flex-start',
                          gap: '8px',
                          padding: '6px 10px',
                          borderRadius: '6px',
                          backgroundColor: isChecked ? 'rgba(56, 189, 248, 0.08)' : 'rgba(255, 255, 255, 0.02)',
                          border: `1px solid ${isChecked ? 'rgba(56, 189, 248, 0.25)' : 'rgba(255, 255, 255, 0.05)'}`,
                          cursor: 'pointer'
                        }}
                      >
                        <input
                          type="checkbox"
                          checked={isChecked}
                          onChange={() => toggleEvent(ev.id)}
                          style={{ marginTop: '3px' }}
                        />
                        <div>
                          <div style={{ fontFamily: 'monospace', fontSize: '0.78rem', color: isChecked ? 'var(--accent)' : 'var(--text-1)', fontWeight: 600 }}>
                            {ev.label}
                          </div>
                          <div style={{ fontSize: '0.7rem', color: 'var(--text-3)' }}>
                            {ev.desc}
                          </div>
                        </div>
                      </label>
                    );
                  })}
                </div>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                <input
                  type="checkbox"
                  id="whEnabled"
                  checked={formData.enabled}
                  onChange={e => setFormData({ ...formData, enabled: e.target.checked })}
                />
                <label htmlFor="whEnabled" style={{ fontSize: '0.8rem', color: 'var(--text-1)', cursor: 'pointer' }}>
                  Enable this webhook immediately
                </label>
              </div>

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '10px', marginTop: '8px' }}>
                <button data-variant="outline"
                  type="button"
                  onClick={() => setModalOpen(false)}
                  className="va-btn"
                >
                  Cancel
                </button>
                <button data-variant="primary"
                  type="submit"
                  className="va-btn"
                >
                  {editingId ? 'Save Changes' : 'Create Webhook'}
                </button>
              </div>
            </form>
          </div>
        </Dialog>
      )}

      {/* Payload Inspection Modal */}
      {selectedPayloadModal && (
        <Dialog label="Delivery payload" onDismiss={() => setSelectedPayloadModal(null)}>
          <div style={{
            width: '100%',
            maxWidth: '600px',
            maxHeight: '80vh',
            backgroundColor: 'var(--surface-1)',
            border: '1px solid var(--border)',
            borderRadius: '16px',
            padding: '1.5rem',
            display: 'flex',
            flexDirection: 'column',
            gap: '1rem'
          }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <h3 style={{ margin: 0, fontSize: '1rem', color: 'var(--text-1)', fontWeight: 600 }}>
                Webhook Delivery Payload
              </h3>
              <button aria-label="Close" title="Close"
                onClick={() => setSelectedPayloadModal(null)}
                style={{ background: 'none', border: 'none', color: 'var(--text-3)', cursor: 'pointer', padding: 0 }}
              >
                <X size={18} />
              </button>
            </div>

            <div style={{ overflowY: 'auto', flex: 1 }}>
              <div style={{ fontSize: '0.74rem', color: 'var(--text-3)', marginBottom: '4px' }}>HTTP POST Body:</div>
              <pre style={{
                backgroundColor: 'var(--surface-2)',
                padding: '12px',
                borderRadius: '8px',
                fontFamily: 'monospace',
                fontSize: '0.74rem',
                color: 'var(--accent)',
                overflowX: 'auto',
                whiteSpace: 'pre-wrap',
                margin: 0
              }}>
                {(() => {
                  try {
                    return JSON.stringify(JSON.parse(selectedPayloadModal.payload), null, 2);
                  } catch {
                    return selectedPayloadModal.payload;
                  }
                })()}
              </pre>

              {selectedPayloadModal.responseBody && (
                <div style={{ marginTop: '12px' }}>
                  <div style={{ fontSize: '0.74rem', color: 'var(--text-3)', marginBottom: '4px' }}>Receiver Response Body:</div>
                  <pre style={{
                    backgroundColor: 'var(--surface-2)',
                    padding: '12px',
                    borderRadius: '8px',
                    fontFamily: 'monospace',
                    fontSize: '0.74rem',
                    color: 'var(--text-3)',
                    overflowX: 'auto',
                    whiteSpace: 'pre-wrap',
                    margin: 0
                  }}>
                    {selectedPayloadModal.responseBody}
                  </pre>
                </div>
              )}
            </div>

            <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
              <button data-variant="outline"
                onClick={() => setSelectedPayloadModal(null)}
                className="va-btn"
              >
                Close
              </button>
            </div>
          </div>
        </Dialog>
      )}

    </div>
  );
};
