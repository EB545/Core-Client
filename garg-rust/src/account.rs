//! Reads the account the GargClient launcher signed in with, and turns it into an Azalea account.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use azalea::auth::sessionserver::{ClientSessionServerError, SessionServerJoinOpts};
use azalea::account::{Account, AccountTrait};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize)]
pub struct SavedAccount {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    #[serde(default)]
    pub expires_at: u64,
    pub offline: bool,
}

#[derive(Default, Deserialize)]
struct Store {
    selected: Option<String>,
    #[serde(default)]
    accounts: Vec<SavedAccount>,
}

/// Same folder the launcher uses.
pub fn data_dir() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("GARGCLIENT_HOME") {
        return Some(PathBuf::from(home));
    }
    directories::ProjectDirs::from("dev", "gargclient", "GargClient").map(|d| d.data_dir().to_path_buf())
}

/// The launcher's selected account (or the one with this uuid).
pub fn load(uuid: Option<&str>) -> Result<SavedAccount, String> {
    let file = data_dir().ok_or("no data folder")?.join("accounts.json");
    let text = std::fs::read_to_string(&file)
        .map_err(|_| "No account found. Add one in the GargClient launcher first.".to_string())?;
    let store: Store = serde_json::from_str(&text).map_err(|e| format!("accounts.json: {e}"))?;
    let want = uuid.map(str::to_string).or(store.selected);
    store
        .accounts
        .into_iter()
        .find(|a| Some(&a.uuid) == want.as_ref())
        .ok_or_else(|| "No account selected. Pick one in the GargClient launcher.".into())
}

/// A Microsoft account whose Minecraft token was already obtained by the launcher.
#[derive(Debug)]
struct LauncherAccount {
    name: String,
    uuid: Uuid,
    token: String,
}

impl AccountTrait for LauncherAccount {
    fn username(&self) -> &str {
        &self.name
    }
    fn uuid(&self) -> Uuid {
        self.uuid
    }
    fn access_token(&self) -> Option<String> {
        Some(self.token.clone())
    }
    fn join<'a>(
        &'a self,
        public_key: &'a [u8],
        private_key: &'a [u8; 16],
        server_id: &'a str,
        proxy: Option<reqwest::Proxy>,
    ) -> Pin<Box<dyn Future<Output = Result<(), ClientSessionServerError>> + Send + 'a>> {
        Box::pin(async move {
            azalea::auth::sessionserver::join(SessionServerJoinOpts {
                access_token: &self.token,
                public_key,
                private_key,
                uuid: &self.uuid,
                server_id,
                proxy,
            })
            .await
        })
    }
}

pub fn to_azalea(acc: &SavedAccount) -> Result<Account, String> {
    if acc.offline {
        return Ok(Account::offline(&acc.name));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if acc.expires_at != 0 && acc.expires_at <= now {
        return Err("Your Microsoft sign-in expired. Open the GargClient launcher once to refresh it.".into());
    }
    let uuid = Uuid::parse_str(&acc.uuid).map_err(|e| format!("bad uuid: {e}"))?;
    Ok(LauncherAccount { name: acc.name.clone(), uuid, token: acc.access_token.clone() }.into())
}
