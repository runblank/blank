//! Where this computer opens its business: here, on this computer, or on Cloud.

use std::path::Path;

use blank_client::Role;
use blank_core::parse_json;

/// The file in a workspace's folder that says where this computer opens its business.
const CLOUD_FILE: &str = "cloud.json";

/// The workspace this computer opens on Cloud and the account's role there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudWorkspace {
    /// The workspace's id, such as `w_0123456789abcdefghij`.
    pub id: String,
    /// What this account may do in the workspace.
    pub role: Role,
}

/// Where this computer opens its business.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    /// Here, on this computer, as the free app opens it.
    Local,
    /// With Cloud. `None` means this computer is used with Cloud and nobody is signed in.
    Cloud(Option<CloudWorkspace>),
}

/// Reads where this computer opens its business from `folder`. A missing file means here on
/// this computer. A file that cannot be read means used with Cloud and nobody signed in, so
/// an old copy of a business that moved is never opened in its place.
pub fn read(folder: &Path) -> Home {
    let path = folder.join(CLOUD_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Home::Local,
        Err(_) => {
            tracing::warn!("cloud.json could not be read");
            return Home::Cloud(None);
        }
    };
    match parse_home(&text) {
        Some(home) => home,
        None => {
            tracing::warn!("cloud.json could not be read");
            Home::Cloud(None)
        }
    }
}

/// Reads the JSON text of `cloud.json`, or `None` when it is not the shape the file has.
fn parse_home(text: &str) -> Option<Home> {
    let document = parse_json(text)?;
    let workspace = document.as_object()?.get("workspace")?;
    if workspace.is_null() {
        return Some(Home::Cloud(None));
    }
    let fields = workspace.as_object()?;
    let id = fields.get("id")?.as_str().filter(|id| !id.is_empty())?;
    let role = match fields.get("role")?.as_str()? {
        "admin" => Role::Admin,
        "member" => Role::Member,
        _ => return None,
    };
    Some(Home::Cloud(Some(CloudWorkspace {
        id: id.to_string(),
        role,
    })))
}
