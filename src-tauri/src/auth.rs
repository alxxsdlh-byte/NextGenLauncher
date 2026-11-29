//! Autenticación: Microsoft (OAuth 2.0 device code -> Xbox Live -> XSTS ->
//! Minecraft Services) y cuentas offline.

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const SCOPE: &str = "XboxLive.signin offline_access";
const MS_DEVICE: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const MS_TOKEN: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";

/// UUID offline idéntico al del servidor vanilla: `UUID.nameUUIDFromBytes("OfflinePlayer:<nombre>")`.
pub fn offline_uuid(name: &str) -> String {
    let mut h = md5::compute(format!("OfflinePlayer:{name}")).0;
    h[6] = (h[6] & 0x0f) | 0x30;
    h[8] = (h[8] & 0x3f) | 0x80;
    hex::encode(h)
}

pub fn valid_username(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Client ID de Azure: ajuste de usuario o valor incrustado al compilar.
pub fn client_id(setting: Option<String>) -> Result<String> {
    if let Some(s) = setting.filter(|s| !s.trim().is_empty()) {
        return Ok(s.trim().to_string());
    }
    if let Some(s) = option_env!("NEXTGEN_MSA_CLIENT_ID") {
        if !s.is_empty() {
            return Ok(s.to_string());
        }
    }
    bail!("Falta el Client ID de Azure. Configúralo en Ajustes → Microsoft (ver README).")
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    pub user_code: String,
    pub device_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
    pub message: String,
}

pub struct MsTokens {
    pub access_token: String,
    pub refresh_token: String,
}

pub struct McLogin {
    pub access_token: String,
    pub expires_in: i64,
    pub uuid: String,
    pub username: String,
    pub xuid: String,
}

fn ms_error(v: &Value) -> String {
    v["error_description"]
        .as_str()
        .or_else(|| v["error"].as_str())
        .unwrap_or("error desconocido")
        .to_string()
}

pub async fn start_device_code(http: &reqwest::Client, client_id: &str) -> Result<DeviceCode> {
    let v: Value = http
        .post(MS_DEVICE)
        .form(&[("client_id", client_id), ("scope", SCOPE)])
        .send()
        .await?
        .json()
        .await?;
    if v.get("error").is_some() {
        bail!("Microsoft: {}", ms_error(&v));
    }
    Ok(DeviceCode {
        user_code: v["user_code"].as_str().unwrap_or_default().into(),
        device_code: v["device_code"].as_str().unwrap_or_default().into(),
        verification_uri: v["verification_uri"]
            .as_str()
            .unwrap_or("https://www.microsoft.com/link")
            .into(),
        expires_in: v["expires_in"].as_u64().unwrap_or(900),
        interval: v["interval"].as_u64().unwrap_or(5),
        message: v["message"].as_str().unwrap_or_default().into(),
    })
}

fn tokens_from(v: &Value) -> Result<MsTokens> {
    Ok(MsTokens {
        access_token: v["access_token"]
            .as_str()
            .ok_or_else(|| anyhow!("Respuesta sin access_token"))?
            .into(),
        refresh_token: v["refresh_token"].as_str().unwrap_or_default().into(),
    })
}

/// Espera a que el usuario introduzca el código en microsoft.com/link.
pub async fn poll_device_code(http: &reqwest::Client, client_id: &str, dc: &DeviceCode) -> Result<MsTokens> {
    let deadline = Instant::now() + Duration::from_secs(dc.expires_in);
    let mut wait = dc.interval.max(1);
    loop {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        if Instant::now() > deadline {
            bail!("El código ha expirado. Vuelve a intentarlo.");
        }
        let v: Value = http
            .post(MS_TOKEN)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", client_id),
                ("device_code", dc.device_code.as_str()),
            ])
            .send()
            .await?
            .json()
            .await?;
        match v["error"].as_str() {
            None => return tokens_from(&v),
            Some("authorization_pending") => continue,
            Some("slow_down") => wait += 5,
            Some("authorization_declined") => bail!("Inicio de sesión cancelado por el usuario."),
            Some("expired_token") => bail!("El código ha expirado."),
            Some(_) => bail!("Microsoft: {}", ms_error(&v)),
        }
    }
}

pub async fn refresh_ms(http: &reqwest::Client, client_id: &str, refresh_token: &str) -> Result<MsTokens> {
    let v: Value = http
        .post(MS_TOKEN)
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh_token),
            ("scope", SCOPE),
        ])
        .send()
        .await?
        .json()
        .await?;
    if v.get("error").is_some() {
        bail!("No se pudo renovar la sesión de Microsoft: {}", ms_error(&v));
    }
    tokens_from(&v)
}

/// Cadena Xbox Live -> XSTS -> Minecraft -> perfil (verifica propiedad del juego).
pub async fn ms_to_minecraft(http: &reqwest::Client, ms_access: &str) -> Result<McLogin> {
    let xbl: Value = http
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .header("Accept", "application/json")
        .json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={ms_access}")
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let xbl_token = xbl["Token"].as_str().ok_or_else(|| anyhow!("Xbox Live sin token"))?;
    let uhs = xbl["DisplayClaims"]["xui"][0]["uhs"]
        .as_str()
        .ok_or_else(|| anyhow!("Xbox Live sin uhs"))?
        .to_string();

    let resp = http
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .header("Accept", "application/json")
        .json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()
        .await?;
    if resp.status().as_u16() == 401 {
        let v: Value = resp.json().await.unwrap_or_default();
        let msg = match v["XErr"].as_u64() {
            Some(2148916233) => "Esta cuenta Microsoft no tiene perfil de Xbox. Crea uno en xbox.com.",
            Some(2148916235) => "Xbox Live no está disponible en tu país.",
            Some(2148916236) | Some(2148916237) => "La cuenta necesita verificación de edad en xbox.com.",
            Some(2148916238) => "Cuenta infantil: debe añadirse a una familia de Microsoft.",
            _ => "Xbox Live rechazó la autorización (XSTS).",
        };
        bail!(msg);
    }
    let xsts: Value = resp.error_for_status()?.json().await?;
    let xsts_token = xsts["Token"].as_str().ok_or_else(|| anyhow!("XSTS sin token"))?;
    let xuid = xsts["DisplayClaims"]["xui"][0]["xid"].as_str().unwrap_or_default().to_string();

    let resp = http
        .post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&json!({ "identityToken": format!("XBL3.0 x={uhs};{xsts_token}") }))
        .send()
        .await?;
    if resp.status().as_u16() == 403 {
        bail!("Minecraft Services rechazó el Client ID (403). Las apps de Azure nuevas deben ser aprobadas por Mojang: https://aka.ms/mce-reviewappid");
    }
    let mc: Value = resp.error_for_status()?.json().await?;
    let access_token = mc["access_token"]
        .as_str()
        .ok_or_else(|| anyhow!("Minecraft sin access_token"))?
        .to_string();
    let expires_in = mc["expires_in"].as_i64().unwrap_or(86400);

    let resp = http
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&access_token)
        .send()
        .await?;
    if resp.status().as_u16() == 404 {
        bail!("Esta cuenta Microsoft no posee Minecraft: Java Edition.");
    }
    let profile: Value = resp.error_for_status()?.json().await?;
    Ok(McLogin {
        access_token,
        expires_in,
        uuid: profile["id"].as_str().unwrap_or_default().into(),
        username: profile["name"].as_str().unwrap_or_default().into(),
        xuid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_uuid_matches_vanilla() {
        // Valor conocido: UUID offline de "Notch" = b50ad385-829d-3141-a216-7e7d7539ba7f
        assert_eq!(offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
    }
    #[test]
    fn usernames() {
        assert!(valid_username("Steve_01"));
        assert!(!valid_username("ab"));
        assert!(!valid_username("bad name"));
    }
}
