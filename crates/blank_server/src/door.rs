//! Who is at a machine's door: the pass a person shows, and whose part of the workspace
//! they may work in.
use crate::{
    pass::{Claims, Role},
    shared::{self, Shared},
};
use axum::http::{HeaderMap, StatusCode, header};
use blank_db::{Account, Arrival, OwnerClaim};
/// Who came in through the door.
pub(crate) struct Visitor {
    /// What the pass says.
    pub(crate) claims: Claims,
    /// The handle that works as this person, or `None` while the workspace is opening.
    pub(crate) db: Option<blank_db::Database>,
}
/// Lets a person in to a machine, or says with which status to refuse them.
pub(crate) async fn let_in(shared: &Shared, headers: &HeaderMap) -> Result<Visitor, StatusCode> {
    if headers.contains_key(header::ORIGIN) {
        return Err(StatusCode::FORBIDDEN);
    }
    let shown = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let now = shared::unix_secs() as i64;
    let claims = shared
        .machine_pass(shown, now)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    seat(shared, claims).await
}
/// Lets `claims` in to the workspace, opening the handle that works as the person they
/// belong to. While the workspace is still opening there is no handle yet.
pub(crate) async fn seat(shared: &Shared, claims: Claims) -> Result<Visitor, StatusCode> {
    let Some(root) = shared.database() else {
        return Ok(Visitor { claims, db: None });
    };
    let account = Account {
        id: claims.sub.clone(),
        email: Some(claims.email.clone()),
        name: claims.name.clone(),
    };
    let login = if claims.role == Role::Admin {
        claim_owner(&root, account).await?
    } else {
        let owner = root.owner().await.map_err(broken)?;
        if owner.as_ref().is_some_and(|owner| owner.id == account.id) {
            claim_owner(&root, account).await?
        } else {
            match root.arrive(account, claims.iat).await {
                Ok(Arrival::Here(login)) => login,
                Ok(Arrival::Refused) => return Err(StatusCode::FORBIDDEN),
                Err(error) => {
                    tracing::warn!(reason = %format!("{error:#}"), "a person could not come in");
                    return Err(StatusCode::FORBIDDEN);
                }
            }
        }
    };
    let db = root.open_person(&login).await.map_err(|error| {
        tracing::warn!(reason = %format!("{error:#}"), "a person's login could not be opened");
        StatusCode::FORBIDDEN
    })?;
    Ok(Visitor {
        claims,
        db: Some(db),
    })
}
/// Claims the workspace for an owner's account, or refuses another account.
async fn claim_owner(root: &blank_db::Database, account: Account) -> Result<String, StatusCode> {
    match root.claim_owner(account).await {
        Ok(OwnerClaim::Claimed(_) | OwnerClaim::Updated(_)) => Ok("admin".to_string()),
        Ok(OwnerClaim::OtherOwner { .. }) => {
            tracing::warn!(
                "a person was turned away because the workspace belongs to another account"
            );
            Err(StatusCode::FORBIDDEN)
        }
        Err(error) => {
            tracing::error!(reason = %format!("{error:#}"), "the workspace owner could not be claimed");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}
/// Logs a database failure and answers with the status for a service that broke down.
fn broken(error: anyhow::Error) -> StatusCode {
    tracing::error!(reason = %format!("{error:#}"), "the door could not read the workspace");
    StatusCode::SERVICE_UNAVAILABLE
}
