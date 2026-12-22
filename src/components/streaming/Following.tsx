import {
  createContext,
  useContext,
  useEffect,
  useState,
  type ReactNode,
} from 'react';
import { actorCredits, titleFrom, type Title } from './catalog';
import { creditsOf, newReleases, type Actor, type Follow } from './releases';

type Alert = { actor: Actor; item: Title; read: boolean };
type State = { actors: Follow[]; alerts: Alert[] };
const Context = createContext<{
  state: State;
  toggle: (actor: Actor) => void;
  markRead: () => void;
  error: string;
} | null>(null);
export const useFollowing = () => useContext(Context)!;

function day() {
  const now = new Date();
  return new Date(now.getTime() - now.getTimezoneOffset() * 60000)
    .toISOString()
    .slice(0, 10);
}

export function Following({
  profile,
  apiKey,
  children,
}: {
  profile: string;
  apiKey?: string;
  children: ReactNode;
}) {
  const storageKey = 'valor_actor_alerts_' + profile;
  const [state, setState] = useState<State>(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(storageKey) || 'null');
      if (Array.isArray(saved?.actors) && Array.isArray(saved?.alerts))
        return saved;
    } catch {}
    return { actors: [], alerts: [] };
  });
  const [error, setError] = useState('');
  useEffect(() => {
    try {
      localStorage.setItem(storageKey, JSON.stringify(state));
    } catch {
      setError('This browser could not save your actors.');
    }
  }, [storageKey, state]);

  const toggle = ({ id, name }: Actor) =>
    setState((prev) => {
      const saved = prev.actors.some((a) => a.id === id);
      return {
        actors: saved
          ? prev.actors.filter((a) => a.id !== id)
          : [...prev.actors, { id, name, since: day(), seen: [] }],
        alerts: saved
          ? prev.alerts.filter((a) => a.actor.id !== id)
          : prev.alerts,
      };
    });
  const markRead = () =>
    setState((prev) => ({
      ...prev,
      alerts: prev.alerts.map((a) => ({ ...a, read: true })),
    }));

  useEffect(() => {
    let stopped = false;
    let running = false;
    const check = async () => {
      if (document.hidden || running) return;
      running = true;
      let failed = false;
      for (const actor of state.actors) {
        if (stopped) return;
        if (actor.since >= day()) continue;
        try {
          const data = await actorCredits(actor, apiKey);
          if (stopped) return;
          const released = newReleases(actor, creditsOf(data), day());
          if (!released.length) continue;
          setState((prev) => {
            const current = prev.actors.find((a) => a.id === actor.id);
            if (!current) return prev;
            const fresh = newReleases(current, released, day());
            const alerts = fresh.map((c) => ({
              actor: { id: actor.id, name: actor.name },
              item: titleFrom(c),
              read: false,
            }));
            const seen = [
              ...current.seen,
              ...fresh.map((c) => c.media_type + '-' + c.id),
            ];
            return {
              actors: prev.actors.map((a) =>
                a.id === actor.id ? { ...a, seen } : a,
              ),
              alerts: [...alerts, ...prev.alerts].slice(0, 100),
            };
          });
        } catch {
          failed = true;
        }
      }
      running = false;
      if (!stopped)
        setError(
          failed
            ? 'Some credits could not be refreshed. Valor will retry automatically.'
            : '',
        );
    };
    void check();
    const timer = window.setInterval(check, 30 * 60 * 1000);
    document.addEventListener('visibilitychange', check);
    return () => {
      stopped = true;
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', check);
    };
  }, [apiKey, state.actors]);

  return (
    <Context.Provider value={{ state, toggle, markRead, error }}>
      {children}
    </Context.Provider>
  );
}
