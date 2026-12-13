//! Microsoft -> Xbox Live -> Minecraft sign-in (device-code flow), plus offline accounts.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::paths::{ensure_parent, Paths};
use crate::progress::{Event, Reporter};

const MS_DEVICE: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const MS_TOKEN: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBL_AUTH: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_AUTH: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_PROFILE: &str = "https://api.minecraftservices.com/minecraft/profile";
const SCOPE: &str = "XboxLive.signin offline_access";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    /// Dashless UUID.
    pub uuid: String,
    pub access_token: String,
    /// Unix seconds when `access_token` expires.
    pub expires_at: u64,
    pub xuid: String,
    /// Microsoft refresh token; None for offline accounts.
    pub refresh_token: Option<String>,
    pub offline: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct AccountStore {
    pub selected: Option<String>,
    pub accounts: Vec<Account>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

impl AccountStore {
    pub fn load(paths: &Paths) -> Result<Self> {
        let f = paths.accounts_file();
        if !f.exists() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_str(&std::fs::read_to_string(f)?)?)
    }

    /// Saved with owner-only permissions on Unix; the refresh token is a credential.
    pub fn save(&self, paths: &Paths) -> Result<()> {
        let f = paths.accounts_file();
        ensure_parent(&f)?;
        std::fs::write(&f, serde_json::to_string_pretty(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    pub fn upsert(&mut self, acc: Account) {
        self.accounts.retain(|a| a.uuid != acc.uuid);
        self.selected = Some(acc.uuid.clone());
        self.accounts.push(acc);
    }

    pub fn selected(&self) -> Option<&Account> {
        let id = self.selected.as_ref()?;
        self.accounts.iter().find(|a| &a.uuid == id)
    }

    pub fn remove(&mut self, uuid: &str) {
        self.accounts.retain(|a| a.uuid != uuid);
        if self.selected.as_deref() == Some(uuid) {
            self.selected = self.accounts.first().map(|a| a.uuid.clone());
        }
    }
}

/// Offline account (singleplayer / offline-mode servers only). Same UUID scheme as vanilla.
pub fn offline(name: &str) -> Result<Account> {
    let ok = (3..=16).contains(&name.len())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok {
        bail!("usernames are 3-16 characters: letters, digits and _");
    }
    use md5::{Digest, Md5};
    let mut hash: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    hash[6] = (hash[6] & 0x0f) | 0x30; // version 3
    hash[8] = (hash[8] & 0x3f) | 0x80; // IETF variant
    Ok(Account {
        name: name.into(),
        uuid: uuid::Uuid::from_bytes(hash).simple().to_string(),
        access_token: "0".into(),
        expires_at: u64::MAX,
        xuid: "0".into(),
        refresh_token: None,
        offline: true,
    })
}

#[derive(Deserialize)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Deserialize)]
struct MsToken {
    access_token: String,
    refresh_token: Option<String>,
}

fn post_form(http: &reqwest::blocking::Client, url: &str, form: &[(&str, &str)]) -> Result<Value> {
    let resp = http.post(url).form(form).send().with_context(|| format!("POST {url}"))?;
    Ok(resp.json()?)
}

/// Full interactive sign-in. Shows a code via `report`, waits for the user.
pub fn login_microsoft(
    http: &reqwest::blocking::Client,
    client_id: &str,
    report: &Reporter,
) -> Result<Account> {
    let dc: DeviceCode = serde_json::from_value(post_form(
        http,
        MS_DEVICE,
        &[("client_id", client_id), ("scope", SCOPE)],
    )?)
    .context("Microsoft didn't return a device code (is the client id right?)")?;
    report(Event::DeviceCode { url: dc.verification_uri.clone(), code: dc.user_code.clone() });

    let deadline = now() + dc.expires_in;
    let mut interval = dc.interval.max(1);
    let token = loop {
        if now() > deadline {
            bail!("the sign-in code expired; try again");
        }
        std::thread::sleep(Duration::from_secs(interval));
        let v = post_form(
            http,
            MS_TOKEN,
            &[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", client_id),
                ("device_code", &dc.device_code),
            ],
        )?;
        match v.get("error").and_then(Value::as_str) {
            None => break serde_json::from_value::<MsToken>(v)?,
            Some("authorization_pending") => continue,
            Some("slow_down") => interval += 5,
            Some("authorization_declined") => bail!("sign-in was declined"),
            Some("expired_token") => bail!("the sign-in code expired; try again"),
            Some(other) => bail!(
                "Microsoft sign-in failed: {other}: {}",
                v.get("error_description").and_then(Value::as_str).unwrap_or("")
            ),
        }
    };
    finish(http, token)
}

/// Refresh an expired Microsoft account without user interaction.
pub fn refresh(http: &reqwest::blocking::Client, client_id: &str, acc: &Account) -> Result<Account> {
    let rt = acc.refresh_token.as_deref().ok_or_else(|| anyhow!("no refresh token"))?;
    let v = post_form(
        http,
        MS_TOKEN,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", rt),
            ("scope", SCOPE),
        ],
    )?;
    if let Some(err) = v.get("error").and_then(Value::as_str) {
        bail!("session expired ({err}); sign in again");
    }
    finish(http, serde_json::from_value(v)?)
}

/// Returns a usable account, refreshing it if it expires within 5 minutes.
pub fn ensure_fresh(
    http: &reqwest::blocking::Client,
    client_id: Option<&str>,
    acc: &Account,
) -> Result<Account> {
    if acc.offline || acc.expires_at > now() + 300 {
        return Ok(acc.clone());
    }
    let id = client_id.ok_or_else(|| anyhow!("set msa_client_id to refresh Microsoft accounts"))?;
    refresh(http, id, acc)
}

fn finish(http: &reqwest::blocking::Client, ms: MsToken) -> Result<Account> {
    // Xbox Live user token
    let xbl: Value = http
        .post(XBL_AUTH)
        .json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={}", ms.access_token)
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()?
        .error_for_status()
        .context("Xbox Live sign-in failed")?
        .json()?;
    let xbl_token = xbl["Token"].as_str().context("no Xbox Live token")?;
    let uhs = xbl["DisplayClaims"]["xui"][0]["uhs"].as_str().context("no user hash")?;

    // XSTS token for Minecraft services
    let resp = http
        .post(XSTS_AUTH)
        .json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()?;
    let status = resp.status();
    let xsts: Value = resp.json()?;
    if !status.is_success() {
        let msg = match xsts["XErr"].as_u64() {
            Some(2148916233) => "this Microsoft account has no Xbox profile; create one at xbox.com first",
            Some(2148916235) => "Xbox Live isn't available in your region",
            Some(2148916236 | 2148916237) => "this account needs adult verification on xbox.com",
            Some(2148916238) => "this is a child account; an adult must add it to a Microsoft family",
            _ => "Xbox (XSTS) sign-in failed",
        };
        bail!("{msg}");
    }
    let xsts_token = xsts["Token"].as_str().context("no XSTS token")?;
    let xuid = xsts["DisplayClaims"]["xui"][0]["xid"].as_str().unwrap_or("0").to_string();

    // Minecraft access token
    let resp = http
        .post(MC_LOGIN)
        .json(&json!({ "identityToken": format!("XBL3.0 x={uhs};{xsts_token}") }))
        .send()?;
    if resp.status().as_u16() == 403 {
        bail!(
            "Minecraft services refused this app. New Azure app ids must be approved by Mojang \
             before they can sign in (see README: 'Microsoft sign-in')."
        );
    }
    let mc: Value = resp.error_for_status().context("Minecraft sign-in failed")?.json()?;
    let access = mc["access_token"].as_str().context("no Minecraft token")?.to_string();
    let expires_in = mc["expires_in"].as_u64().unwrap_or(86400);

    // Profile (also proves the account owns the game)
    let resp = http.get(MC_PROFILE).bearer_auth(&access).send()?;
    if resp.status().as_u16() == 404 {
        bail!("this account doesn't own Minecraft: Java Edition");
    }
    let profile: Value = resp.error_for_status()?.json()?;

    Ok(Account {
        name: profile["name"].as_str().context("no profile name")?.into(),
        uuid: profile["id"].as_str().context("no profile id")?.into(),
        access_token: access,
        expires_at: now() + expires_in,
        xuid,
        refresh_token: ms.refresh_token,
        offline: false,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn offline_uuid_matches_vanilla() {
        // Vanilla's UUID.nameUUIDFromBytes("OfflinePlayer:Notch")
        let a = super::offline("Notch").unwrap();
        assert_eq!(a.uuid, "b50ad385829d3141a2167e7d7539ba7f");
        assert!(super::offline("x").is_err());
        assert!(super::offline("bad name").is_err());
    }
}
