use crate::{Challenge, Prompt};
use anyhow::{Result, bail};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

pub type Changed = Arc<dyn Fn() + Send + Sync>;
type PendingChallenge = (Challenge, oneshot::Sender<Option<Vec<String>>>);
pub struct Broker {
    pending: Mutex<HashMap<String, PendingChallenge>>,
    changed: Changed,
}
impl Broker {
    pub fn new(changed: Changed) -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            changed,
        }
    }
    pub fn list(&self) -> Vec<Challenge> {
        self.pending
            .lock()
            .unwrap()
            .values()
            .map(|(c, _)| c.clone())
            .collect()
    }
    pub fn cancel(&self, owner: &str) {
        let removed = {
            let mut pending = self.pending.lock().unwrap();
            let before = pending.len();
            pending.retain(|_, (challenge, _)| challenge.owner != owner);
            pending.len() != before
        };
        if removed {
            (self.changed)();
        }
    }
    pub fn respond(&self, id: &str, response: Option<Vec<String>>) -> Result<()> {
        let (_, sender) = self
            .pending
            .lock()
            .unwrap()
            .remove(id)
            .ok_or_else(|| anyhow::anyhow!("This connection prompt has expired"))?;
        let _ = sender.send(response);
        (self.changed)();
        Ok(())
    }
    pub async fn ask(
        &self,
        owner: &str,
        kind: &str,
        title: &str,
        detail: &str,
        prompts: Vec<Prompt>,
        cancel: &CancellationToken,
    ) -> Result<Vec<String>> {
        let id = uuid::Uuid::new_v4().to_string();
        let challenge = Challenge {
            id: id.clone(),
            owner: owner.into(),
            kind: kind.into(),
            title: title.into(),
            detail: detail.into(),
            prompts,
        };
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap()
            .insert(id.clone(), (challenge, tx));
        (self.changed)();
        let result = tokio::select! {
            _ = cancel.cancelled() => None,
            result = tokio::time::timeout(Duration::from_secs(300), rx) => result.ok().and_then(Result::ok).flatten(),
        };
        if self.pending.lock().unwrap().remove(&id).is_some() {
            (self.changed)();
        }
        match result {
            Some(values) => Ok(values),
            None => bail!("Connection cancelled or authentication prompt expired"),
        }
    }
}
