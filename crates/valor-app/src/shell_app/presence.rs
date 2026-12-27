//! Discord IPC runs off the UI thread. Only publish the type of playback.
use discord_rich_presence::{activity::Activity, DiscordIpc, DiscordIpcClient};
use std::sync::mpsc;
use valor_ui::{shell::ApiConnectionStatus as Status, shell_state::ShellState};

#[derive(Default)]
pub(super) struct Presence {
    last: Option<(String, Option<&'static str>)>,
    worker: Option<mpsc::Sender<Option<&'static str>>>,
    results: Option<mpsc::Receiver<Status>>,
}

fn connect(id: &str) -> Result<DiscordIpcClient, Status> {
    if id.parse::<u64>().unwrap_or_default() == 0 {
        return Err(Status::Invalid("Enter a Discord application ID".into()));
    }
    let mut client = DiscordIpcClient::new(id);
    let unavailable = |_| Status::Unreachable("Open Discord on this computer".into());
    client.connect_ipc().map_err(unavailable)?;
    client
        .send(serde_json::json!({"v":1,"client_id":id}), 0)
        .map_err(unavailable)?;
    let (_, reply) = client.recv().map_err(unavailable)?;
    if reply["evt"] != "READY" {
        return Err(Status::Invalid(
            "Discord rejected the application ID".into(),
        ));
    }
    Ok(client)
}

impl Presence {
    pub(super) fn update(
        &mut self,
        state: &mut ShellState,
        ctx: &egui::Context,
        activity: Option<&'static str>,
        check: bool,
    ) {
        let id = state.settings.discord_client_id.trim();
        let disabled = !state.settings.discord_rpc_enabled;
        let changed = self
            .last
            .as_ref()
            .is_some_and(|(previous, _)| previous != id);
        if changed || check || (disabled && self.last.is_some()) {
            *self = Self::default();
            state.api_connection_checking.remove("discord");
            state.api_connection_status.remove("discord");
        }
        if disabled || id.is_empty() {
            return;
        }
        if let Some(rx) = &self.results {
            while let Ok(result) = rx.try_recv() {
                state.api_connection_checking.remove("discord");
                state.api_connection_status.insert("discord".into(), result);
            }
        }
        if !check && self.last.as_ref().map(|(_, a)| *a).unwrap_or_default() == activity {
            return;
        }
        self.last = Some((id.to_owned(), activity));
        if let Some(tx) = self.worker.take() {
            if tx.send(activity).is_ok() {
                self.worker = Some(tx);
                return;
            }
        }
        if activity.is_none() && !check {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let (status, results) = mpsc::channel();
        self.results = Some(results);
        self.worker = Some(tx);
        state.api_connection_checking.insert("discord".into());
        let id = id.to_owned();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let report = |result| {
                let _ = status.send(result);
                ctx.request_repaint();
            };
            let mut client = match connect(&id) {
                Ok(client) => client,
                Err(error) => return report(error),
            };
            report(Status::Active);
            // A check alone never publishes an activity.
            if activity.is_some() {
                for next in std::iter::once(activity).chain(rx) {
                    let Some(label) = next else { break };
                    if client.set_activity(Activity::new().details(label)).is_err() {
                        report(Status::Unreachable("Discord disconnected".into()));
                        break;
                    }
                }
                let _ = client.clear_activity();
            }
            let _ = client.close();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discord_check_requires_sharing_and_reports_invalid_id() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.discord_client_id = "invalid".into();
        state.settings.discord_rpc_enabled = false;
        let mut presence = Presence::default();
        presence.update(&mut state, &ctx, None, true);
        assert!(!state.api_connection_checking.contains("discord"));
        state.settings.discord_rpc_enabled = true;
        presence.update(&mut state, &ctx, None, true);
        assert!(state.api_connection_checking.contains("discord"));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while state.api_connection_checking.contains("discord") && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
            presence.update(&mut state, &ctx, None, false);
        }
        assert!(matches!(state.api_connection_status.get("discord"), Some(Status::Invalid(_))));
        state.settings.discord_rpc_enabled = false;
        presence.update(&mut state, &ctx, None, false);
        assert!(!state.api_connection_status.contains_key("discord"));
    }
}
